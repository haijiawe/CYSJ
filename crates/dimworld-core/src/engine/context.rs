//! 上下文构建：单聊、群聊、续写、重生成与记忆挂载。

use crate::clock::{idle_duration_label, next_roll_nonce};
use crate::*;

const RELATIONSHIP_LOG_PROMPT_LIMIT: usize = 6;

impl Engine {
    pub fn new(store: Store, model: Arc<dyn ModelPort>, config: EngineConfig) -> Self {
        Self {
            store,
            model,
            config,
        }
    }

    /// 用引擎当前 tokenizer 计数。API 记账和上下文预览都走同一把尺子。
    pub fn count_tokens(&self, text: &str) -> usize {
        count_tokens_scaled(text, self.config.tokenizer, self.config.estimate_scale)
    }

    /// 读角色卡/聊天/世界书 → 编译本轮 prompt。
    pub fn build_context(
        &self,
        character_id: &str,
        chat_id: &str,
        user_input: &str,
        author_note: Option<&str>,
    ) -> Result<PromptBuild, EngineError> {
        let chat = self.store.load_chat(character_id, chat_id)?;
        self.build_context_from_chat(character_id, &chat, user_input, author_note, false)
    }

    /// continue：不追加 user 消息，让模型从最后一条 assistant 接着写。
    pub fn build_context_continue(
        &self,
        character_id: &str,
        chat_id: &str,
        author_note: Option<&str>,
    ) -> Result<PromptBuild, EngineError> {
        let chat = self.store.load_chat(character_id, chat_id)?;
        self.build_context_from_chat(character_id, &chat, "", author_note, true)
    }

    /// 从传入的聊天快照编译，调用方可以传“截断掉最后一条回复”的副本来做 regenerate。
    pub fn build_context_from_chat(
        &self,
        character_id: &str,
        chat: &ChatFile,
        user_input: &str,
        author_note: Option<&str>,
        continue_mode: bool,
    ) -> Result<PromptBuild, EngineError> {
        self.build_context_from_chat_extra(
            character_id,
            chat,
            user_input,
            author_note,
            continue_mode,
            &[],
        )
    }

    /// 与 [`Engine::build_context_from_chat`] 相同，但额外注入向量记忆片段。
    /// 检索本身是异步的，所以由 API/宿主先查再传，核心编译器保持同步。
    pub fn build_context_from_chat_extra(
        &self,
        character_id: &str,
        chat: &ChatFile,
        user_input: &str,
        author_note: Option<&str>,
        continue_mode: bool,
        extra_memory: &[String],
    ) -> Result<PromptBuild, EngineError> {
        self.build_context_from_chat_memory(ChatContextInput {
            character_id,
            chat,
            user_input,
            author_note,
            continue_mode,
            generation_type: if continue_mode { "continue" } else { "normal" },
            memory: &MemoryBundle::default(),
            extra_memory,
            vectorized_world_info: &[],
        })
    }

    /// 单聊的多作用域记忆入口。`memory` 由 API 按 global/character/chat 召回。
    pub fn build_context_from_chat_memory(
        &self,
        input: ChatContextInput<'_>,
    ) -> Result<PromptBuild, EngineError> {
        let mut character = self.store.load_character(input.character_id)?;
        let actor = self.store.load_actor(input.character_id).ok();
        let actor_world = actor.as_ref().and_then(|actor| actor.world_id.as_deref());
        // 单聊也把阵营当作角色身份的一部分。群聊在 roster 里单独注入，
        // 这里只处理单聊，避免同一段设定重复两次。
        if let Some(faction) = actor
            .as_ref()
            .and_then(|actor| actor.faction.as_deref())
            .map(str::trim)
            .filter(|faction| !faction.is_empty())
        {
            let line = format!("【阵营】{faction}");
            if character.description.trim().is_empty() {
                character.description = line;
            } else {
                character.description = format!("{}\n\n{line}", character.description.trim_end());
            }
        }
        self.build_context_with_card(&character, actor_world, None, input)
    }

    /// 群聊：以发言者的角色卡为主，把群成员名单作为额外 system 片段注入。
    /// 群聊历史仍然按普通聊天文件保存，发言者由 API 显式指定。
    pub fn build_group_context(
        &self,
        input: GroupContextInput<'_>,
    ) -> Result<PromptBuild, EngineError> {
        self.build_group_context_with_memory(input)
    }

    /// 群聊的多作用域记忆入口。`memory` 只应包含当前发言者可见的
    /// `group_member` 私有记忆；其他成员的私有记忆由 API 过滤掉。
    pub fn build_group_context_with_memory(
        &self,
        input: GroupContextInput<'_>,
    ) -> Result<PromptBuild, EngineError> {
        let GroupContextInput {
            group,
            speaker_id,
            chat,
            user_input,
            author_note,
            continue_mode,
            generation_type,
            extra_memory,
            vectorized_world_info,
            memory,
            present_ids,
        } = input;
        let empty_memory = MemoryBundle::default();
        let memory = memory.unwrap_or(&empty_memory);
        if !group.contains_member(speaker_id) {
            return Err(EngineError::GroupMemberNotFound(speaker_id.to_string()));
        }
        let present_ids: &[String] = present_ids.unwrap_or(group.members.as_slice());
        let mut speaker = self.store.load_character(speaker_id)?;
        let speaker_actor = self.store.load_actor(speaker_id).ok();
        let speaker_label = speaker_actor
            .as_ref()
            .map(|actor| actor.display_name.trim())
            .filter(|name| !name.is_empty())
            .unwrap_or(&speaker.name)
            .to_string();
        let mut roster = Vec::new();
        let mut merged_fields = GroupMergedFields::default();
        let include_disabled = group.generation_mode.includes_disabled_cards();
        for member_id in present_ids {
            if member_id == speaker_id {
                continue;
            }
            if let Ok(card) = self.store.load_character(member_id) {
                let actor = self.store.load_actor(member_id).ok();
                let label = actor
                    .as_ref()
                    .map(|actor| actor.display_name.trim())
                    .filter(|name| !name.is_empty())
                    .unwrap_or(&card.name);
                let faction = actor
                    .as_ref()
                    .and_then(|actor| actor.faction.as_deref())
                    .map(str::trim)
                    .filter(|faction| !faction.is_empty())
                    .map(|faction| format!("，阵营：{faction}"))
                    .unwrap_or_default();
                let desc = clip_chars(card.description.trim(), 220);
                roster.push(format!("- {label}（{}）{faction}：{desc}", card.id));
                if group.generation_mode.merges_cards()
                    && (!group.disabled_members.contains(member_id) || include_disabled)
                {
                    merged_fields.push(&card, group);
                }
            }
        }
        if group.generation_mode.merges_cards() {
            merged_fields.apply(&mut speaker);
        }
        // 群场景是这一场的硬设定；角色卡里的个人开场场景（例如沈照微的
        // 「丹房炸炉」）不能盖过群场景，否则演员会把别幕当成现在。
        if let Some(scenario) = group
            .scenario
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            speaker.scenario = scenario.to_string();
        }
        let mut group_note = format!(
            "\n\n[群聊场景]\n群名：{}。\n当前发言者：{}。\n在场角色：\n{}",
            group.name,
            speaker_label,
            roster.join("\n")
        );
        if let Some(faction) = speaker_actor
            .as_ref()
            .and_then(|actor| actor.faction.as_deref())
            .map(str::trim)
            .filter(|faction| !faction.is_empty())
        {
            group_note.push_str(&format!("\n当前发言者阵营：{faction}。"));
        }
        if let Some(scene) = group
            .scene_name
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            group_note.push_str(&format!("\n当前场景：{scene}。"));
        }
        if let Some(scenario) = group
            .scenario
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            group_note.push_str(&format!("\n场景设定：{scenario}"));
        }
        if let Some(world) = group
            .world_id
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            group_note.push_str(&format!("\n所属世界：{world}。"));
        }
        group_note.push_str(
            "\n你不是旁白，也不是导演。请只写当前发言者这一轮的第一人称动作与对白；不要写其他角色的动作、台词、心理或旁白，不要用“他/她”叙述别人，不要替其他角色说话，不要复述整段群聊。保持各角色称呼与关系一致。",
        );
        if speaker.description.trim().is_empty() {
            speaker.description = group_note.trim().to_string();
        } else {
            speaker.description.push_str(&group_note);
        }
        // 群聊历史里可能有“只对某个成员可见”的悄悄话；当前发言者
        // 只能看到公开消息和自己可见的消息。世界书计时仍按可见历史估算。
        let mut visible_chat = chat.clone();
        visible_chat.messages.retain(|message| {
            !message.is_hidden()
                && message.is_visible_to(speaker_id)
                && message_in_presence(message, speaker_id)
        });
        visible_chat.timing_len_hint = Some(visible_chat.messages.len() + 1);
        // 群摘要和群向量一样属于导演/舞台层；演员只带自己的角色记忆和
        // 群私有记忆。这里清掉副本里的摘要，避免它绕过记忆策略进入提示词。
        let mut prompt_settings = visible_chat.settings();
        if prompt_settings.memory_summary.is_some() {
            prompt_settings.memory_summary = None;
            visible_chat.set_settings(&prompt_settings);
        }
        let world_id = group.world_id.clone().or_else(|| {
            speaker_actor
                .as_ref()
                .and_then(|actor| actor.world_id.clone())
        });
        // 演员看得到“谁让过话”，才不会把“每轮三个人都接”当成群聊默认。
        // 存在 header 里而不是聊天正文里，避免把舞台记录显示给玩家。
        let author_note_with_floor = match (author_note, chat.floor_summary(8, 4)) {
            (Some(note), Some(floor)) => Some(format!("{note}\n\n{floor}")),
            (Some(note), None) => Some(note.to_string()),
            (None, Some(floor)) => Some(floor),
            (None, None) => None,
        };
        self.build_context_with_card(
            &speaker,
            world_id.as_deref(),
            Some(group),
            ChatContextInput {
                character_id: speaker_id,
                chat: &visible_chat,
                user_input,
                author_note: author_note_with_floor.as_deref(),
                continue_mode,
                generation_type,
                memory,
                extra_memory,
                vectorized_world_info,
            },
        )
    }

    fn build_context_with_card(
        &self,
        character: &CharacterCard,
        world_id: Option<&str>,
        group: Option<&Group>,
        input: ChatContextInput<'_>,
    ) -> Result<PromptBuild, EngineError> {
        let ChatContextInput {
            character_id,
            chat,
            user_input,
            author_note,
            continue_mode,
            generation_type,
            memory,
            extra_memory,
            vectorized_world_info,
        } = input;
        let preset = self.effective_preset(chat);
        let mut settings = self.effective_settings_with_preset(chat, preset.clone());
        // 群场景常用第二人称写“你”。“你”不是无名路人，而是玩家本人。
        // 玩家没设 persona 时，至少把这条身份关系注入，否则演员只能看到
        // 一个叫 User 的陌生名字，会把开场冲突当成别人的事。
        if let Some(group) = group
            && settings.persona_description.trim().is_empty()
            && group
                .scenario
                .as_deref()
                .is_some_and(|scenario| scenario.contains('你') || scenario.contains("玩家"))
        {
            settings.persona_description =
                "你是这场戏的玩家。场景设定里的“你”就是你本人，不是旁白、不是路过的陌生人；场景中写在“你”身上的事都是你的真实处境。角色对玩家的认知和态度按场景设定处理。".to_string();
        }
        if chat.settings().prompt_order.is_none()
            && let Some(order) = preset.prompt_order_for_character(character_id)
        {
            settings.prompt_order = order;
        }
        // `chat_metadata.scenario` / `system_prompt` 只覆盖本会话。
        let mut effective_character = character.clone();
        if let Some(scenario) = settings
            .scenario_override
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            effective_character.scenario = scenario.to_string();
        }
        if let Some(system_prompt) = settings
            .system_prompt_override
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            effective_character.system_prompt = system_prompt.to_string();
        }
        // 场景状态和角色认知是“这一场”的硬事实，追加在角色场景之后。
        // 只注入当前发言角色自己的 belief，避免群聊里互相看穿底牌。
        let mut scene_block = chat
            .scene_state()
            .and_then(|state| {
                let rendered = state.render();
                if rendered.trim().is_empty() {
                    None
                } else {
                    Some(format!("【当前场景状态】\n{rendered}"))
                }
            })
            .unwrap_or_default();
        let beliefs = chat.beliefs_for(character_id);
        if !beliefs.is_empty() {
            let lines = beliefs
                .iter()
                .map(ActorBelief::render)
                .collect::<Vec<_>>()
                .join("\n");
            if !scene_block.is_empty() {
                scene_block.push_str("\n\n");
            }
            scene_block.push_str("【角色认知】\n");
            scene_block.push_str(&lines);
        }
        if settings.relationship_log_in_prompt {
            let lines = self.relationship_log_prompt_lines(
                chat,
                character_id,
                &effective_character.name,
                &settings.user_name,
            );
            if !lines.is_empty() {
                if !scene_block.is_empty() {
                    scene_block.push_str("\n\n");
                }
                scene_block.push_str("【最近关系变化】\n");
                scene_block.push_str(&lines.join("\n"));
            }
        }
        if !scene_block.is_empty() {
            let scenario = effective_character.scenario.trim_end();
            let scene_block = clip_chars(&scene_block, 6000);
            effective_character.scenario = if scenario.is_empty() {
                scene_block
            } else {
                format!("{scenario}\n\n{scene_block}")
            };
        }
        let world_id = settings.world_id.as_deref().or(world_id);
        let mut entries = self.world_info_for_card(&effective_character, character_id, world_id)?;
        entries.retain(|entry| !settings.disabled_world_info.contains(&entry.uid));
        // 群场景已经给了本场 scenario，世界书里的“主线大纲/开场钩子”写的是
        // 另一幕的开局（例如丹房炸炉），继续注入会把演员从当前场景拽走。
        // 场景模式只保留世界设定、势力、规则这类背景条目。
        let has_scene_script = group
            .and_then(|group| group.scenario.as_deref())
            .map(str::trim)
            .is_some_and(|scenario| !scenario.is_empty());
        if has_scene_script {
            entries.retain(|entry| !is_story_outline_world_info(entry));
        }
        entries.retain(|entry| {
            entry.applies_to_character(
                &effective_character.id,
                &effective_character.name,
                &effective_character.tags,
            )
        });
        let variables = self.store.load_variable_store(chat)?;
        // 正则规则本轮只读一次：世界书拼装（prompt 层）与历史副本改写共用。
        let regex_rules = self.store.load_regex_rules().unwrap_or_default();

        let prompt_settings = PromptSettings {
            max_context: preset.max_context.max(1),
            reserved_tokens: self.config.reserved_tokens,
            world_info_budget_ratio: self.config.world_info_budget_ratio,
            world_info_budget_cap: self.config.world_info_budget_cap,
            world_info_roll_nonce: if self.config.world_info_random_each_generation {
                next_roll_nonce()
            } else {
                0
            },
            scan_depth: self.config.scan_depth,
            tokenizer: self.config.tokenizer,
            estimate_scale: self.config.estimate_scale,
            recursive_world_info: self.config.recursive_world_info,
            max_recursion_steps: self.config.max_recursion_steps,
            min_activations: self.config.world_info_min_activations,
            min_activations_depth_max: self.config.world_info_min_activations_depth_max,
            use_group_scoring: self.config.world_info_use_group_scoring,
            prompt_order: settings.prompt_order.clone(),
            instruct: settings.instruct.clone(),
            timed_world_info: chat.timed_world_info(),
            world_info_timing: WorldInfoTiming {
                current_len: chat
                    .timing_len_hint
                    .unwrap_or(chat.messages.len() + usize::from(!continue_mode)),
                after_len: chat
                    .timing_len_hint
                    .map(|len| len + 1)
                    .unwrap_or(if continue_mode {
                        chat.messages.len()
                    } else {
                        chat.messages.len() + 2
                    }),
            },
            now: macro_time_now(),
            custom_prompts: settings.custom_prompts.clone(),
            variables,
            model: self.config.model.clone(),
            generation_type: generation_type.to_string(),
            idle_duration: idle_duration_label(chat),
            group_name: String::new(),
            group_members: Vec::new(),
            group_not_muted: Vec::new(),
            not_char: Vec::new(),
            extra_depth_prompts: Vec::new(),
            vectorized_world_info: vectorized_world_info.to_vec(),
            world_info_regex_rules: regex_rules.clone(),
        };
        let mut prompt_settings = prompt_settings;
        if let Some(group) = group {
            let include_disabled = group.generation_mode.includes_disabled_cards();
            let mut members = Vec::new();
            let mut not_muted = Vec::new();
            let mut extra_depth = Vec::new();
            for member_id in &group.members {
                if member_id == character_id {
                    continue;
                }
                let Ok(card) = self.store.load_character(member_id) else {
                    continue;
                };
                let disabled = group.disabled_members.contains(member_id);
                if disabled && !include_disabled {
                    continue;
                }
                members.push(card.name.clone());
                if !disabled {
                    not_muted.push(card.name.clone());
                }
                if group.generation_mode.merges_cards()
                    && let Some(depth) = card.depth_prompt.clone()
                {
                    extra_depth.push(depth);
                }
            }
            prompt_settings.group_name = group.name.clone();
            prompt_settings.not_char = members.clone();
            prompt_settings.group_members = members;
            prompt_settings.group_not_muted = not_muted;
            prompt_settings.extra_depth_prompts = extra_depth;
        }
        let author_note = author_note
            .map(ToOwned::to_owned)
            .or_else(|| settings.author_note.clone());
        let author_note = author_note.as_deref();

        // 带深度范围的正则和角色卡脚本只改这次送进 prompt 的历史副本，聊天文件保持原样。
        let has_history_global = regex_rules
            .iter()
            .any(|rule| rule.enabled && rule.max_depth > 0 && !rule.display_only);
        let has_history_card = effective_character
            .regex_scripts
            .iter()
            .any(|script| script.enabled);
        let history_messages = if has_history_global || has_history_card {
            rewrite_history_with_regex_for_character(
                &regex_rules,
                Some(&effective_character),
                &chat.messages,
            )
        } else {
            chat.messages.clone()
        };

        let input = PromptInput {
            character: &effective_character,
            persona_name: &settings.user_name,
            persona_description: &settings.persona_description,
            chat: &history_messages,
            world_info: &entries,
            preset: &preset,
            user_input,
            author_note,
            author_note_depth: settings.author_note_depth,
            author_note_interval: settings.author_note_interval,
            author_note_position: settings.author_note_position,
            author_note_role: settings.author_note_role,
            settings: prompt_settings,
        };
        let memory_text = render_memory(memory, settings.memory_summary.as_deref(), extra_memory);
        // 问「昨天」这类相对时间时，把那段原始记录附在记忆后面。
        // 追加而不是替换最近历史：一句话里的「她」还得靠最近几轮才定位得到。
        let memory_text = match story_time::transcript_for_query(&chat.messages, user_input) {
            Some(transcript) => Some(match memory_text {
                Some(text) => format!("{text}\n\n{transcript}"),
                None => transcript,
            }),
            None => memory_text,
        };
        let plan = {
            let memory = memory_text.as_deref();
            if generation_type == "impersonate" {
                // 代写玩家发言：历史照旧，末尾追加 impersonation 控制提示；
                // user_input 是 `/impersonate <提示>` 的附加要求，不是玩家消息。
                compile_impersonate_with_memory(&input, memory)
            } else if continue_mode {
                compile_continue_with_memory(&input, memory)
            } else {
                compile_with_memory(&input, memory)
            }
        };

        // 变量宏是生成副作用：本地变量写回聊天 header，全局变量写回
        // data/variables.json；即使随后请求失败，也与防抖语义一致。
        let mut chat_out = chat.clone();
        chat_out.set_variables(&plan.variables.chat);
        self.store.save_global_variables(&plan.variables.global)?;

        Ok(PromptBuild {
            character: character.clone(),
            chat: chat_out,
            plan,
            settings,
            memory: memory.clone(),
        })
    }

    /// 只把「当前发言角色自己作为 actor」的最近关系变化渲染成提示词行。
    /// 群聊里其他角色对其他角色的关系变化属于私有认知，不在这里泄露。
    fn relationship_log_prompt_lines(
        &self,
        chat: &ChatFile,
        character_id: &str,
        character_name: &str,
        user_name: &str,
    ) -> Vec<String> {
        let changes = chat.relationship_log();
        changes
            .iter()
            .rev()
            .filter(|change| change.actor_id.trim() == character_id.trim())
            .take(RELATIONSHIP_LOG_PROMPT_LIMIT)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|change| {
                let target = self.relationship_target_name(
                    &change.target_id,
                    character_id,
                    character_name,
                    user_name,
                );
                let after = change.after_trust.clamp(-100, 100);
                let before = change.before_trust.clamp(-100, 100);
                let attitude = change.after_attitude.trim();
                match change.kind.as_str() {
                    "formed" => {
                        if attitude.is_empty() {
                            format!("- 对{target}：新形成认知，信任 {after}/100")
                        } else {
                            format!("- 对{target}：新形成认知，信任 {after}/100，态度：{attitude}")
                        }
                    }
                    "removed" => {
                        format!("- 对{target}：不再保留旧认知（原信任 {before}/100）")
                    }
                    _ => {
                        if change.trust_delta != 0 {
                            let delta = if change.trust_delta > 0 {
                                format!("+{}", change.trust_delta)
                            } else {
                                change.trust_delta.to_string()
                            };
                            let mut line =
                                format!("- 对{target}：信任 {before}→{after}（{delta}）");
                            if !attitude.is_empty() {
                                line.push_str(&format!("，态度：{attitude}"));
                            }
                            line
                        } else if !attitude.is_empty() && attitude != change.before_attitude.trim()
                        {
                            format!("- 对{target}：态度更新为 {attitude}")
                        } else {
                            format!("- 对{target}：认知更新")
                        }
                    }
                }
            })
            .collect()
    }

    fn relationship_target_name(
        &self,
        target_id: &str,
        character_id: &str,
        character_name: &str,
        user_name: &str,
    ) -> String {
        let target_id = target_id.trim();
        if target_id.is_empty() {
            return "对方".into();
        }
        if target_id == character_id {
            return character_name.trim().to_string();
        }
        if target_id.eq_ignore_ascii_case("user") || target_id.eq_ignore_ascii_case("player") {
            let user_name = user_name.trim();
            return if user_name.is_empty() {
                "玩家".into()
            } else {
                user_name.to_string()
            };
        }
        if let Ok(card) = self.store.load_character(target_id)
            && !card.name.trim().is_empty()
        {
            return card.name.trim().to_string();
        }
        if let Ok(actor) = self.store.load_actor(target_id)
            && !actor.display_name.trim().is_empty()
        {
            return actor.display_name.trim().to_string();
        }
        target_id.to_string()
    }
}
