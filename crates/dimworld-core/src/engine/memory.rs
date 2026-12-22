//! 记忆摘要与事实抽取。

use crate::*;
use dimworld_llm::ChatUsage;

impl Engine {
    /// 用当前模型把“旧消息 + 已有摘要”压缩成一段新的长期摘要。
    ///
    /// 这里只生成候选文本，不写回聊天；由 API/UI 让用户确认后再保存到
    /// `ChatSettings.memory_summary`。最近的 `keep_recent` 条消息留给正常上下文，
    /// 不进入摘要请求。
    pub async fn summarize_memory(
        &self,
        character_id: &str,
        chat_id: &str,
        keep_recent: usize,
    ) -> Result<MemorySummary, EngineError> {
        let character = self.store.load_character(character_id)?;
        let chat = self.store.load_chat(character_id, chat_id)?;
        let settings = self.effective_settings(&chat);
        let keep_recent = keep_recent.min(200);

        let history: Vec<_> = chat
            .messages
            .iter()
            .filter(|m| !m.is_system && !m.active_text().trim().is_empty())
            .collect();
        if history.len() <= keep_recent {
            return Err(EngineError::NotEnoughHistory);
        }
        let older = &history[..history.len() - keep_recent];
        let user_name = settings.user_name.as_str();
        let char_name = character.name.as_str();
        let previous = settings
            .memory_summary
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        // 摘要请求本身也要有预算；优先保留更近的旧消息，避免把整个旧历史
        // 一次性塞给上游。单条消息过长时截断，不让一条水聊占满预算。
        let prompt_budget = self.config.max_context.saturating_sub(1600).max(600);
        let mut used_tokens = previous
            .map(|text| {
                count_tokens_scaled(text, self.config.tokenizer, self.config.estimate_scale)
            })
            .unwrap_or(0)
            + 48;
        let mut selected: Vec<String> = Vec::new();
        for message in older.iter().rev() {
            let speaker = if message.is_user {
                user_name
            } else {
                char_name
            };
            let text = clip_chars(message.active_text(), 1800);
            let line = format!("{speaker}：{text}");
            let cost =
                count_tokens_scaled(&line, self.config.tokenizer, self.config.estimate_scale);
            if used_tokens + cost > prompt_budget && !selected.is_empty() {
                break;
            }
            used_tokens += cost;
            selected.push(line);
        }
        selected.reverse();

        let mut payload = String::new();
        if let Some(summary) = previous {
            payload.push_str("已有长期摘要：\n");
            payload.push_str(summary);
            payload.push_str("\n\n");
        }
        payload.push_str("待压缩的旧消息：\n");
        payload.push_str(&selected.join("\n"));
        payload.push_str(
            "\n\n请把已有摘要与新消息合并成新的长期摘要。只输出摘要正文，不要标题、分析或前后说明。",
        );

        let request = ChatRequest {
            model: self.config.model.clone(),
            messages: vec![
                InMessage::new(
                    "system",
                    "你是角色扮演对话的长期记忆压缩器。只记录已发生的事实：人物、关系、地点、目标、承诺、物品、伤势和未解决的冲突。不要写对白、心理描写或评价，不要编造；使用原对话的主要语言；第三人称，按时间顺序，尽量简短，保留专有名词。",
                ),
                InMessage::new("user", payload),
            ],
            temperature: 0.2,
            top_p: 0.9,
            max_tokens: Some(700),
            frequency_penalty: 0.0,
            presence_penalty: 0.0,
            top_k: None,
            min_p: 0.0,
            repetition_penalty: 1.0,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: std::collections::BTreeMap::new(),
            reasoning_effort: None,
            stop: Vec::new(),
            tools: Vec::new(),
        };

        let mut stream = self.model.stream_chat(request).await?;
        let mut text = String::new();
        let mut usage = None;
        while let Some(chunk) = stream.next().await {
            match chunk? {
                ChatDelta::Content(piece) => text.push_str(&piece),
                ChatDelta::Usage(value) => usage = Some(value),
                _ => {}
            }
        }
        let summary = text.trim().trim_start_matches("摘要：").trim().to_string();
        if summary.is_empty() {
            return Err(EngineError::EmptySummary);
        }

        Ok(MemorySummary {
            summary,
            covered_messages: selected.len(),
            total_messages: history.len(),
            keep_recent,
            usage,
        })
    }

    /// 群聊摘要。`member` 为 None 时只读公开消息，产出群共享记忆；
    /// 指定成员时读“该成员能看到的公开 + 悄悄话”，产出成员私有记忆。
    pub async fn summarize_group_memory(
        &self,
        group_id: &str,
        chat_id: &str,
        keep_recent: usize,
        member: Option<&str>,
    ) -> Result<MemorySummary, EngineError> {
        self.summarize_group_memory_scoped(group_id, chat_id, keep_recent, member, None)
            .await
    }

    /// 只压缩一个地点内的可见消息，产出该地点的本地摘要。
    /// 不读取全局 `memory_summary`，避免把玩家在另一地点做过的事带进来。
    pub async fn summarize_group_memory_at(
        &self,
        group_id: &str,
        chat_id: &str,
        keep_recent: usize,
        location: &str,
    ) -> Result<MemorySummary, EngineError> {
        let location = location.trim();
        if location.is_empty() {
            return Err(EngineError::NotEnoughHistory);
        }
        self.summarize_group_memory_scoped(group_id, chat_id, keep_recent, None, Some(location))
            .await
    }

    async fn summarize_group_memory_scoped(
        &self,
        group_id: &str,
        chat_id: &str,
        keep_recent: usize,
        member: Option<&str>,
        location: Option<&str>,
    ) -> Result<MemorySummary, EngineError> {
        let group = self.store.load_group(group_id)?;
        let chat = self.store.load_group_chat(group_id, chat_id)?;
        let keep_recent = keep_recent.min(200);
        let visible: Vec<_> = chat
            .messages
            .iter()
            .filter(|m| !m.is_system && !m.active_text().trim().is_empty())
            .filter(|m| match member {
                Some(id) => m.is_visible_to(id),
                None => m.is_visible_to(""),
            })
            .filter(|m| location.is_none_or(|location| message_visible_in_location(m, location)))
            .collect();
        if visible.len() <= keep_recent {
            return Err(EngineError::NotEnoughHistory);
        }
        let older = &visible[..visible.len() - keep_recent];
        let scope = match member {
            Some(id) => MemoryScope::GroupMember {
                group_id: group.id.clone(),
                character_id: id.to_string(),
            },
            None => MemoryScope::Group {
                group_id: group.id.clone(),
            },
        };
        let previous = if let Some(location) = location {
            chat.scene_state()
                .and_then(|state| state.location_summary(location).map(str::to_string))
        } else {
            self.store
                .load_memory(&scope)
                .unwrap_or_default()
                .into_iter()
                .filter(|record| record.kind == MemoryKind::Summary)
                .max_by_key(|record| record.updated_at_ms)
                .map(|record| record.text)
        };
        let user_name = chat
            .header
            .get("user_name")
            .and_then(|value| value.as_str())
            .unwrap_or("User")
            .to_string();
        let prompt_budget = self.config.max_context.saturating_sub(1600).max(600);
        let mut used_tokens = previous
            .as_deref()
            .map(|text| {
                count_tokens_scaled(text, self.config.tokenizer, self.config.estimate_scale)
            })
            .unwrap_or(0)
            + 48;
        let mut selected: Vec<String> = Vec::new();
        for message in older.iter().rev() {
            let speaker = if message.is_user {
                user_name.as_str()
            } else {
                message.name.as_str()
            };
            let text = clip_chars(message.active_text(), 1600);
            let line = format!("{speaker}：{text}");
            let cost =
                count_tokens_scaled(&line, self.config.tokenizer, self.config.estimate_scale);
            if used_tokens + cost > prompt_budget && !selected.is_empty() {
                break;
            }
            used_tokens += cost;
            selected.push(line);
        }
        selected.reverse();

        let mut payload = String::new();
        payload.push_str(&format!("群聊：{}\n", group.name));
        if let Some(location) = location {
            payload.push_str(&format!("地点：{}\n", location.trim()));
        }
        if let Some(summary) = previous {
            payload.push_str(if location.is_some() {
                "已有本地点摘要：\n"
            } else {
                "已有群摘要：\n"
            });
            payload.push_str(&summary);
            payload.push_str("\n\n");
        }
        payload.push_str("待压缩的消息：\n");
        payload.push_str(&selected.join("\n"));
        if let Some(location) = location {
            payload.push_str(&format!(
                "\n\n请输出新的本地点摘要。只写发生在「{}」、这个地点的人能看见或听见的公开事实：谁做了什么、关系变化、承诺、冲突、地点与物品状态。不要写其他地点发生的事，不要写对白、心理描写或评价；不要编造；使用原对话的主要语言；第三人称，按时间顺序。",
                location.trim()
            ));
        } else {
            payload.push_str(
                "\n\n请输出新的摘要。只写群内共同经历的事实：谁做了什么、关系变化、承诺、冲突、地点与物品状态。不要写对白、心理描写或评价；不要编造；使用原对话的主要语言；第三人称，按时间顺序。",
            );
        }
        let request = ChatRequest {
            model: self.config.model.clone(),
            messages: vec![
                InMessage::new(
                    "system",
                    if let Some(location) = location {
                        format!(
                            "你是多人角色扮演的分地点记忆压缩器。只记录发生在「{}」、这个地点的人能看见或听见的公开事实，不要写其他地点发生的事，也不要把任何悄悄话写进来。",
                            location.trim()
                        )
                    } else if member.is_some() {
                        "你是多人角色扮演的成员私有记忆压缩器。只记录该成员亲眼所见、亲耳所听或自己做过的事，不要把别人的悄悄话写进来。".to_string()
                    } else {
                        "你是多人角色扮演群聊的共享记忆压缩器。只记录所有成员都看见的公开事实，不要包含任何悄悄话。".to_string()
                    },
                ),
                InMessage::new("user", payload),
            ],
            temperature: 0.2,
            top_p: 0.9,
            max_tokens: Some(700),
            frequency_penalty: 0.0,
            presence_penalty: 0.0,
            top_k: None,
            min_p: 0.0,
            repetition_penalty: 1.0,
            dynatemp_range: 0.0,
            dynatemp_exponent: 1.0,
            logit_bias: std::collections::BTreeMap::new(),
            reasoning_effort: None,
            stop: Vec::new(),
            tools: Vec::new(),
        };
        let mut stream = self.model.stream_chat(request).await?;
        let mut text = String::new();
        let mut usage = None;
        while let Some(chunk) = stream.next().await {
            match chunk? {
                ChatDelta::Content(piece) => text.push_str(&piece),
                ChatDelta::Usage(value) => usage = Some(value),
                _ => {}
            }
        }
        let summary = text.trim().trim_start_matches("摘要：").trim().to_string();
        if summary.is_empty() {
            return Err(EngineError::EmptySummary);
        }
        Ok(MemorySummary {
            summary,
            covered_messages: selected.len(),
            total_messages: visible.len(),
            keep_recent,
            usage,
        })
    }

    /// 从一段已经按可见性过滤过的 transcript 里抽取候选事实。
    /// 不写盘，不决定 scope；调用方负责去重和保存。
    pub async fn extract_memory_facts(
        &self,
        transcript: &str,
        context_hint: &str,
    ) -> Result<Vec<ExtractedFact>, EngineError> {
        self.extract_memory_facts_with_usage(transcript, context_hint)
            .await
            .map(|(facts, _)| facts)
    }

    /// 与 `extract_memory_facts` 相同，但同时带回模型调用实际返回的 token 用量
    /// （最后一次成功/尝试的流；上游没给就是 `None`），供 API 层入账。
    pub async fn extract_memory_facts_with_usage(
        &self,
        transcript: &str,
        context_hint: &str,
    ) -> Result<(Vec<ExtractedFact>, Option<ChatUsage>), EngineError> {
        let transcript = transcript.trim();
        if transcript.is_empty() {
            return Err(EngineError::NotEnoughHistory);
        }
        let system = "你是角色扮演长期记忆抽取器。只抽取对话里明确发生、明确说出的事实：身份、关系、承诺、偏好、秘密、地点/物品/伤势变化。不要写对白、心理描写、推测或评价，不要编造。使用原对话的主要语言。只输出 JSON 数组，不要 Markdown、标题或解释。数组元素格式：{\"kind\":\"fact|event|relationship|promise|preference|secret|world_state\",\"text\":\"第三人称一句话\",\"subject\":\"user|character:<id>|group:<id>|world:<id>|null\",\"importance\":0到100,\"confidence\":0到1,\"supersedes\":[\"旧记忆 id\"]}。不要输出故事内时间；时间不进入记忆和提示词。只有新事实明确否定、替换或更新某条已知记忆时才填 supersedes，否则省略该字段；没有可抽取的事实就输出 []。";
        let payload = format!(
            "上下文：{context_hint}\n\n只能从下面的 transcript 抽取；不要引用 transcript 之外的信息。\n\n{transcript}"
        );
        let mut last_error = None;
        for attempt in 0..2 {
            let system_prompt = if attempt == 0 {
                system.to_string()
            } else {
                format!(
                    "{system}\n上一次输出没有 JSON 数组。这次只输出数组本身，第一个字符必须是 [，不要任何解释。"
                )
            };
            let request = ChatRequest {
                model: self
                    .config
                    .memory_model
                    .clone()
                    .unwrap_or_else(|| self.config.model.clone()),
                messages: vec![
                    InMessage::new("system", system_prompt),
                    InMessage::new("user", payload.clone()),
                ],
                temperature: if attempt == 0 { 0.15 } else { 0.0 },
                top_p: 0.9,
                // 推理模型会先烧掉一大段思考再吐 JSON；900 token 的旧预算在免费模型上
                // 经常只出思考、不出数组，抽取直接报“找不到 JSON 数组”。给足 4k。
                max_tokens: Some(4_096),
                frequency_penalty: 0.0,
                presence_penalty: 0.0,
                top_k: None,
                min_p: 0.0,
                repetition_penalty: 1.0,
                dynatemp_range: 0.0,
                dynatemp_exponent: 1.0,
                logit_bias: std::collections::BTreeMap::new(),
                reasoning_effort: None,
                stop: Vec::new(),
                tools: Vec::new(),
            };
            let mut stream = self.model.stream_chat(request).await?;
            let mut text = String::new();
            let mut usage = None;
            while let Some(chunk) = stream.next().await {
                match chunk? {
                    ChatDelta::Content(piece) => text.push_str(&piece),
                    ChatDelta::Usage(value) => usage = Some(value),
                    _ => {}
                }
            }
            match parse_extracted_facts(&text) {
                Ok(facts) => return Ok((facts, usage)),
                Err(err) => last_error = Some(err),
            }
        }
        Err(last_error.unwrap_or_else(|| EngineError::BadMemoryOutput("记忆抽取没有输出".into())))
    }
}
