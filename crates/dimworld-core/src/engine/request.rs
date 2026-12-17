//! 模型请求参数组装与消息提交。

use crate::*;

impl Engine {
    pub fn chat_request(&self, plan: &PromptPlan) -> ChatRequest {
        self.request_with_settings(plan, SamplingParams::from_preset(&self.config.preset))
    }

    pub fn chat_request_for(&self, build: &PromptBuild) -> ChatRequest {
        self.request_with_settings(&build.plan, SamplingParams::from_settings(&build.settings))
    }

    fn request_with_settings(&self, plan: &PromptPlan, sampling: SamplingParams) -> ChatRequest {
        ChatRequest {
            model: self.config.model.clone(),
            messages: plan
                .messages
                .iter()
                .map(|m| {
                    if let Some(name) = &m.name {
                        InMessage::named(m.role.clone(), name.clone(), m.content.clone())
                    } else {
                        InMessage::new(m.role.clone(), m.content.clone())
                    }
                })
                .collect(),
            temperature: sampling.temperature,
            top_p: sampling.top_p,
            max_tokens: if sampling.max_tokens > 0 {
                Some(sampling.max_tokens as u32)
            } else {
                None
            },
            frequency_penalty: sampling.frequency_penalty,
            presence_penalty: sampling.presence_penalty,
            top_k: sampling.top_k,
            min_p: sampling.min_p,
            repetition_penalty: sampling.repetition_penalty,
            dynatemp_range: sampling.dynatemp_range,
            dynatemp_exponent: sampling.dynatemp_exponent,
            logit_bias: sampling.logit_bias,
            reasoning_effort: sampling.reasoning_effort,
            stop: sampling.stop,
            tools: Vec::new(),
        }
    }

    /// 生成前先把用户消息落盘：即使上游失败，用户输入也不会丢。
    pub fn commit_user(
        &self,
        character_id: &str,
        chat_id: &str,
        text: &str,
    ) -> Result<ChatFile, EngineError> {
        self.commit_user_as(character_id, chat_id, text, &self.config.user_name)
    }

    pub fn commit_user_as(
        &self,
        character_id: &str,
        chat_id: &str,
        text: &str,
        user_name: &str,
    ) -> Result<ChatFile, EngineError> {
        let chat =
            self.store
                .append_message(character_id, chat_id, ChatMessage::user(user_name, text))?;
        Ok(chat)
    }

    /// 生成结束后把助手消息落盘，返回最新聊天。
    pub fn commit_assistant(
        &self,
        character_id: &str,
        chat_id: &str,
        text: &str,
    ) -> Result<ChatFile, EngineError> {
        let name = self
            .store
            .load_character(character_id)
            .map(|c| c.name)
            .unwrap_or_else(|_| "Assistant".into());
        let mut message = ChatMessage::assistant(name, text);
        message.set_emotion_from_text();
        let chat = self.store.append_message(character_id, chat_id, message)?;
        Ok(chat)
    }

    /// continue 的结果接在最后一条 assistant 上，不新起一条消息。
    pub fn commit_continuation(
        &self,
        character_id: &str,
        chat_id: &str,
        text: &str,
        expression: Option<&str>,
    ) -> Result<ChatFile, EngineError> {
        let mut chat = self.store.load_chat(character_id, chat_id)?;
        let Some(index) = chat
            .messages
            .iter()
            .rposition(|m| !m.is_user && !m.is_system)
        else {
            return self.commit_assistant(character_id, chat_id, text);
        };
        let message = &mut chat.messages[index];
        let active = message.active_text().to_string();
        let merged = format!("{active}{text}");
        if message.swipes.is_empty() {
            message.swipes = vec![active];
            message.swipe_id = 0;
        }
        if let Some(slot) = message.swipes.get_mut(message.swipe_id) {
            *slot = merged.clone();
        }
        message.mes = merged;
        if let Some(emotion) = expression {
            message.set_emotion(emotion);
        } else {
            message.set_emotion_from_text();
        }
        self.store.save_chat(character_id, chat_id, &chat)?;
        Ok(chat)
    }
}
