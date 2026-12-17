//! 会话生效预设、采样设置、默认聊天设置与世界书加载。

use crate::*;

impl Engine {
    /// 合并聊天级覆盖和默认配置。UI 改的是 ChatSettings，真正生效在这里。
    /// 绑定 persona 时，persona 的名称/描述优先于会话里手填的 user_name。
    /// 会话绑定的预设优先；预设被删除或读取失败时回落到服务启动预设。
    pub fn effective_preset(&self, chat: &ChatFile) -> GenerationPreset {
        let name = chat.settings().preset_name;
        name.filter(|name| !name.trim().is_empty())
            .and_then(|name| self.store.load_preset(&name).ok())
            .unwrap_or_else(|| self.config.preset.clone())
    }

    pub fn effective_settings(&self, chat: &ChatFile) -> GenerationSettings {
        let preset = self.effective_preset(chat);
        self.effective_settings_with_preset(chat, preset)
    }

    pub(super) fn effective_settings_with_preset(
        &self,
        chat: &ChatFile,
        preset: GenerationPreset,
    ) -> GenerationSettings {
        let overrides = chat.settings();
        let persona = overrides.persona_id.as_deref().and_then(|id| {
            self.store
                .load_personas()
                .ok()?
                .into_iter()
                .find(|persona| persona.id == id)
        });
        let user_name = persona
            .as_ref()
            .map(|persona| persona.name.clone())
            .or_else(|| overrides.user_name.clone())
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| self.config.user_name.clone());
        let persona_description = persona
            .as_ref()
            .map(|persona| persona.description.clone())
            .or(overrides.persona_description.clone())
            .unwrap_or_else(|| self.config.persona_description.clone());
        let mut custom_prompts = preset.custom_prompts.clone();
        custom_prompts.extend(overrides.custom_prompts);
        GenerationSettings {
            user_name,
            persona_description,
            memory_summary: overrides.memory_summary.filter(|v| !v.trim().is_empty()),
            author_note_depth: overrides
                .author_note_depth
                .unwrap_or(self.config.author_note_depth),
            author_note: overrides.author_note,
            author_note_interval: overrides.author_note_interval.unwrap_or(1),
            author_note_position: overrides.author_note_position.unwrap_or(0),
            author_note_role: overrides.author_note_role.unwrap_or(0),
            scenario_override: overrides.scenario_override,
            system_prompt_override: overrides.system_prompt_override,
            world_id: overrides.world_id,
            temperature: overrides.temperature.unwrap_or(preset.temperature),
            top_p: overrides.top_p.unwrap_or(preset.top_p),
            max_tokens: overrides
                .max_tokens
                .unwrap_or_else(|| preset.max_tokens.max(1) as u32),
            frequency_penalty: overrides
                .frequency_penalty
                .unwrap_or(preset.frequency_penalty),
            presence_penalty: overrides
                .presence_penalty
                .unwrap_or(preset.presence_penalty),
            top_k: overrides.top_k.unwrap_or(preset.top_k),
            min_p: overrides.min_p.unwrap_or(preset.min_p),
            repetition_penalty: overrides
                .repetition_penalty
                .unwrap_or(preset.repetition_penalty),
            dynatemp_range: overrides.dynatemp_range.unwrap_or(preset.dynatemp_range),
            dynatemp_exponent: overrides
                .dynatemp_exponent
                .unwrap_or(preset.dynatemp_exponent),
            logit_bias: overrides
                .logit_bias
                .unwrap_or_else(|| preset.logit_bias.clone()),
            reasoning_effort: overrides
                .reasoning_effort
                .or_else(|| preset.reasoning_effort.clone()),
            stop: {
                let mut stop = preset.stop.clone();
                if let Some(instruct) = preset
                    .instruct
                    .as_ref()
                    .filter(|instruct| instruct.enabled && instruct.sequences_as_stop_strings)
                    && !instruct.stop_sequence.trim().is_empty()
                    && !stop.iter().any(|item| item == &instruct.stop_sequence)
                {
                    stop.push(instruct.stop_sequence.clone());
                }
                stop
            },
            disabled_world_info: overrides.disabled_world_info,
            prompt_order: overrides
                .prompt_order
                .unwrap_or_else(|| DEFAULT_PROMPT_ORDER.to_vec()),
            custom_prompts,
            instruct: overrides
                .instruct
                .filter(|instruct| instruct.enabled)
                .or_else(|| preset.instruct.clone())
                .unwrap_or_default(),
            vector_memory_enabled: overrides.vector_memory_enabled.unwrap_or(true),
        }
    }

    /// 给 UI 的默认值；聊天级没有覆盖时就是这些。
    pub fn default_chat_settings(&self) -> ChatSettings {
        ChatSettings {
            user_name: Some(self.config.user_name.clone()),
            persona_description: Some(self.config.persona_description.clone()),
            persona_id: None,
            preset_name: None,
            hidden: false,
            memory_summary: None,
            author_note: None,
            author_note_depth: Some(self.config.author_note_depth),
            author_note_interval: Some(1),
            author_note_position: Some(0),
            author_note_role: Some(0),
            scenario_override: None,
            system_prompt_override: None,
            world_id: None,
            variables: None,
            temperature: Some(self.config.preset.temperature),
            top_p: Some(self.config.preset.top_p),
            max_tokens: Some(self.config.preset.max_tokens.max(1) as u32),
            frequency_penalty: Some(self.config.preset.frequency_penalty),
            presence_penalty: Some(self.config.preset.presence_penalty),
            top_k: Some(self.config.preset.top_k),
            min_p: Some(self.config.preset.min_p),
            repetition_penalty: Some(self.config.preset.repetition_penalty),
            dynatemp_range: Some(self.config.preset.dynatemp_range),
            dynatemp_exponent: Some(self.config.preset.dynatemp_exponent),
            logit_bias: None,
            reasoning_effort: self.config.preset.reasoning_effort.clone(),
            disabled_world_info: Vec::new(),
            prompt_order: Some(DEFAULT_PROMPT_ORDER.to_vec()),
            custom_prompts: Vec::new(),
            instruct: Some(InstructSettings::default()),
            vector_memory_enabled: Some(true),
            // 16 条消息（约 8 个来回）触发一次摘要，保留最近 6 条原文；
            // 更旧的进入 memory_summary，再由向量记忆按需召回。
            auto_summarize_after: Some(16),
            auto_vector_index: Some(true),
        }
    }

    /// 合并默认世界书、角色卡内嵌世界书、角色同名世界书，以及演员档案绑定的世界书；
    /// 这条列表也用于舞台右栏的世界书面板，必须和生成时的实际来源一致。
    /// 按 key+content 去重。
    pub fn world_info(&self, character_id: &str) -> Result<Vec<WorldInfoEntry>, EngineError> {
        let character = self.store.load_character(character_id)?;
        let actor_world = self
            .store
            .load_actor(character_id)
            .ok()
            .and_then(|actor| actor.world_id);
        self.world_info_for_card(&character, character_id, actor_world.as_deref())
    }

    /// 群聊上下文预览/调试用的合并世界书：群世界优先，没有时才用发言者
    /// actor 的 world_id；角色卡内嵌书和默认书始终在。
    pub fn group_world_info(
        &self,
        group: &Group,
        speaker_id: &str,
    ) -> Result<Vec<WorldInfoEntry>, EngineError> {
        let speaker = self.store.load_character(speaker_id)?;
        let world_id = group.world_id.clone().or_else(|| {
            self.store
                .load_actor(speaker_id)
                .ok()
                .and_then(|actor| actor.world_id)
        });
        self.world_info_for_card(&speaker, speaker_id, world_id.as_deref())
    }

    pub(super) fn world_info_for_card(
        &self,
        character: &CharacterCard,
        character_id: &str,
        world_id: Option<&str>,
    ) -> Result<Vec<WorldInfoEntry>, EngineError> {
        let default_book = self.store.load_world(&self.config.world_name)?;
        let character_book = if character_id == self.config.world_name {
            Default::default()
        } else {
            self.store.load_world(character_id)?
        };
        let extra_book = match world_id.map(str::trim).filter(|id| !id.is_empty()) {
            Some(id) if id != character_id && id != self.config.world_name => {
                self.store.load_world(id)?
            }
            _ => Default::default(),
        };
        let mut entries: Vec<_> = default_book.entries.into_values().collect();
        entries.extend(character.character_book_entries());
        entries.extend(character_book.entries.into_values());
        entries.extend(extra_book.entries.into_values());
        let mut seen = std::collections::HashSet::new();
        entries.retain(|e| seen.insert(format!("{}|{}", e.key.join(","), e.content)));
        Ok(entries)
    }
}
