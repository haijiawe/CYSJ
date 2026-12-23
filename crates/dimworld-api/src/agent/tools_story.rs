//! 剧情与世界观读取/更新工具。

use super::*;

pub(crate) struct WorldBookReadTool {
    pub(crate) store: Store,
    pub(crate) default_world: String,
}

#[async_trait]
impl Tool for WorldBookReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "worldbook.read",
            "读取当前世界或指定世界的世界书条目，可按关键词过滤；只读，不会修改世界书。",
            json!({
                "type": "object",
                "properties": {
                    "world": {"type": "string", "description": "世界名；省略时读取当前世界"},
                    "query": {"type": "string", "description": "在关键词、备注和正文里过滤"},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 30},
                    "include_disabled": {"type": "boolean", "description": "是否包含已禁用条目，默认 false"}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let world =
            optional_text_arg(&arguments, "world").unwrap_or_else(|| self.default_world.clone());
        if !self.store.world_exists(&world) {
            return Err(ToolError::Failed(format!("世界书 {world} 不存在")));
        }
        let query = optional_text_arg(&arguments, "query").map(|value| value.to_lowercase());
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(12)
            .clamp(1, 30) as usize;
        let include_disabled = arguments
            .get("include_disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let book = self
            .store
            .load_world(&world)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let total = book.entries.len();
        let mut entries: Vec<_> = book
            .entries
            .into_iter()
            .filter(|(_, entry)| include_disabled || !entry.disable)
            .filter(|(_, entry)| {
                let Some(query) = query.as_deref() else {
                    return true;
                };
                entry.key.join(" ").to_lowercase().contains(query)
                    || entry.keysecondary.join(" ").to_lowercase().contains(query)
                    || entry.comment.to_lowercase().contains(query)
                    || entry.content.to_lowercase().contains(query)
            })
            .collect();
        let matched = entries.len();
        entries.sort_by(|left, right| {
            left.1
                .order
                .cmp(&right.1.order)
                .then_with(|| left.0.cmp(&right.0))
        });
        entries.truncate(limit);
        let entries: Vec<Value> = entries
            .into_iter()
            .map(|(id, entry)| json!({"id": id, "entry": entry}))
            .collect();
        Ok(json!({
            "world": world,
            "total": total,
            "matched": matched,
            "count": entries.len(),
            "entries": entries
        }))
    }
}

/// 读取角色卡。角色 id 缺省取当前运行的角色；只读。
pub(crate) struct CharacterReadTool {
    pub(crate) store: Store,
}

#[async_trait]
impl Tool for CharacterReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "character.read",
            "读取角色的完整角色卡（人设、开场白、示例对话、系统提示等）；只读。",
            json!({
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "角色 id；省略时读取当前角色"}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let id = optional_text_arg(&arguments, "id")
            .or_else(|| context.actor_id.clone())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                ToolError::InvalidArguments("缺少角色 id，且当前运行没有角色上下文".into())
            })?;
        let card = self
            .store
            .load_character(&id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({"id": id, "character": card}))
    }
}

/// 读取当前会话的场景快照。场景是聊天 header 的一部分，不占聊天正文。
pub(crate) struct SceneReadTool {
    pub(crate) store: Store,
}

#[async_trait]
impl Tool for SceneReadTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "scene.read",
            "读取当前会话的场景状态（故事日、时段、地点、在场角色、近期事件、备注、已排期的世界节拍）；只读。",
            json!({"type": "object", "properties": {}}),
            ToolPermission::Read,
        )
    }

    async fn call(&self, _arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let (character, chat_id) = context_character_chat(context)?;
        let chat = self
            .store
            .load_chat(&character, &chat_id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let mut scene = chat.scene_state().unwrap_or_default();
        scene.day = None;
        scene.time_of_day.clear();
        scene.weather.clear();
        scene.location_weather.clear();
        scene.clock_minutes = 0;
        Ok(json!({
            "character": character,
            "chat": chat_id,
            "exists": self.store.chat_exists(&character, &chat_id),
            "scene": scene,
            "rendered": scene.render(),
            "empty": scene.is_empty()
        }))
    }
}

/// 更新当前会话的场景快照。只做局部覆盖，未提供的字段保持原值。
pub(crate) struct SceneUpdateTool {
    pub(crate) store: Store,
}

#[async_trait]
impl Tool for SceneUpdateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "scene.update",
            "更新当前会话的场景状态。未提供的字段保持原值；字符串传空串清除，数组传 [] 清除。场景只记地点、在场、近期事件和备注，不记时间与天气。写操作需要 allow_write。",
            json!({
                "type": "object",
                "properties": {
                    "location": {"type": "string", "description": "当前地点"},
                    "present": {"type": "array", "items": {"type": "string"}, "description": "在场角色 id；传 [] 清空"},
                    "recent_events": {"type": "array", "items": {"type": "string"}, "description": "近期事件；传 [] 清空"},
                    "append_event": {"type": "string", "description": "追加一条近期事件，保留最近 20 条"},
                    "notes": {"type": "string", "description": "场景备注"},
                    "reset": {"type": "boolean", "description": "先清空整个场景，再应用本次字段"}
                }
            }),
            ToolPermission::Write,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let (character, chat_id) = context_character_chat(context)?;
        if !self.store.chat_exists(&character, &chat_id) {
            return Err(ToolError::Failed(format!(
                "会话 {character}/{chat_id} 不存在，不能更新场景"
            )));
        }
        let mut chat = self
            .store
            .load_chat(&character, &chat_id)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let mut scene = if arguments
            .get("reset")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            SceneState::default()
        } else {
            chat.scene_state().unwrap_or_default()
        };
        scene.day = None;
        scene.time_of_day.clear();
        scene.weather.clear();
        scene.location_weather.clear();
        scene.clock_minutes = 0;
        if arguments.get("location").is_some() {
            scene.location = optional_text_arg(&arguments, "location").unwrap_or_default();
        }
        if let Some(present) = text_list_arg(&arguments, "present")? {
            scene.present = present;
        }
        if let Some(events) = text_list_arg(&arguments, "recent_events")? {
            scene.recent_events = events;
        }
        if let Some(event) = optional_text_arg(&arguments, "append_event") {
            scene.recent_events.push(event);
            let keep_from = scene.recent_events.len().saturating_sub(20);
            scene.recent_events.drain(..keep_from);
        }
        if arguments.get("notes").is_some() {
            scene.notes = optional_text_arg(&arguments, "notes").unwrap_or_default();
        }
        scene.updated_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_millis() as u64)
            .unwrap_or_default();
        chat.set_scene_state(&scene);
        let scene = chat.scene_state().unwrap_or(scene);
        self.store
            .save_chat(&character, &chat_id, &chat)
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        Ok(json!({
            "updated": true,
            "character": character,
            "chat": chat_id,
            "scene": scene,
            "rendered": scene.render(),
            "empty": scene.is_empty()
        }))
    }
}

/// 生成摘要候选，不写回聊天。需要落库时交给 memory.write。
pub(crate) struct SummaryCreateTool {
    pub(crate) state: Arc<ApiState>,
}

#[async_trait]
impl Tool for SummaryCreateTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "summary.create",
            "把当前会话较早的消息压缩成一段长期摘要候选；只返回候选文本，不写回聊天。需要保存时再用 memory.write。",
            json!({
                "type": "object",
                "properties": {
                    "keep_recent": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 50,
                        "description": "保留最近多少条消息不进摘要，默认 6"
                    }
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, context: &ToolContext) -> Result<Value, ToolError> {
        let (character, chat_id) = context_character_chat(context)?;
        let keep_recent = arguments
            .get("keep_recent")
            .and_then(Value::as_u64)
            .unwrap_or(6)
            .clamp(1, 50) as usize;
        let summary = self
            .state
            .engine
            .summarize_memory(&character, &chat_id, keep_recent)
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        if let Some(usage) = summary.usage {
            crate::record_generation_usage_tokens_for(
                &self.state.engine,
                &self.state.engine.config.model,
                "memory_summary",
                &character,
                &chat_id,
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.cached_tokens,
            )
            .await;
        }
        Ok(json!({
            "character": character,
            "chat": chat_id,
            "summary": summary.summary,
            "covered_messages": summary.covered_messages,
            "total_messages": summary.total_messages,
            "keep_recent": summary.keep_recent,
            "saved": false,
            "note": "摘要只是候选，未写回聊天；需要保存时调用 memory.write"
        }))
    }
}
