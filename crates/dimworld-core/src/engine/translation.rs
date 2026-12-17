//! 单段文本翻译。

use crate::*;

impl Engine {
    /// 用当前模型翻译一段文本。它不写聊天，只返回候选译文；
    /// 保留原文中的专有名词、语气和换行，不添加解释。
    pub async fn translate(
        &self,
        text: &str,
        target_language: &str,
    ) -> Result<String, EngineError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(EngineError::EmptyTranslation);
        }
        let language = if target_language.trim().is_empty() {
            "简体中文"
        } else {
            target_language.trim()
        };
        let request = ChatRequest {
            model: self.config.model.clone(),
            messages: vec![
                InMessage::new(
                    "system",
                    "你是角色扮演对话的翻译器。只输出译文，不要标题、解释、注释或前后说明。保留原文的换行、称谓、专有名词、语气和角色口吻；不要改写剧情，不要添加原文没有的信息。",
                ),
                InMessage::new(
                    "user",
                    format!("把下面这段文本翻译成{language}：\n\n{text}"),
                ),
            ],
            temperature: 0.2,
            top_p: 0.9,
            max_tokens: Some(1200),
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
        let mut output = String::new();
        while let Some(chunk) = stream.next().await {
            if let ChatDelta::Content(piece) = chunk? {
                output.push_str(&piece);
            }
        }
        let translated = output
            .trim()
            .trim_start_matches("译文：")
            .trim()
            .to_string();
        if translated.is_empty() {
            return Err(EngineError::EmptyTranslation);
        }
        Ok(translated)
    }
}
