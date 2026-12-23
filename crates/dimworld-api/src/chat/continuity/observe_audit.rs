//! 场景账本的上一轮审计与玩家因果记录。

use super::*;

impl SceneLedger {
    pub(crate) fn audit_previous_round(&mut self, messages: &[ChatMessage], current_turn: usize) {
        if current_turn <= 1 || self.last_turn >= current_turn - 1 {
            return;
        }
        let target = current_turn - 1;
        let Some(start) = user_message_index(messages, target) else {
            self.last_turn = target;
            return;
        };
        let end = user_message_index(messages, target + 1).unwrap_or(messages.len());
        let replies: Vec<&ChatMessage> = messages[start + 1..end]
            .iter()
            .filter(|message| {
                !message.is_user
                    && !message.is_system
                    && !message.is_hidden()
                    && is_public_message(message)
            })
            .collect();
        let private_replies: Vec<&ChatMessage> = messages[start + 1..end]
            .iter()
            .filter(|message| {
                !message.is_user
                    && !message.is_system
                    && !message.is_hidden()
                    && !is_public_message(message)
            })
            .collect();
        // 这一拍用户和演员一起说了什么：线有没有被接住，不能只看演员，
        // 用户主动问“那三个人呢”也算把它重新拉回舞台。
        let round_text = messages[start..end]
            .iter()
            .filter(|message| !message.is_hidden())
            .map(|message| message.mes.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        self.record_private_messages(&private_replies, target);

        // 先把这一拍的问题答没答看清，再用它检查有没有人改口。
        for question in &mut self.open_questions {
            if question.status != "open" || question.asked_turn > target {
                continue;
            }
            if let Some(answer) = answer_in_replies(question, &replies, &self.present) {
                question.status = "answered".into();
                question.answer = answer.clone();
                for beat in self.causal.iter_mut().filter(|beat| {
                    beat.source == "player"
                        && beat.turn == question.asked_turn
                        && beat.status == "open"
                }) {
                    beat.status = "resolved".into();
                    if !beat.effect.contains(&answer) {
                        beat.effect = clip(&format!("{}；已回应：{answer}", beat.effect), 220);
                    }
                }
            } else if target.saturating_sub(question.asked_turn) >= QUESTION_EXPIRY_TURNS {
                // 玩家可以不接、角色也可以挡过去；连续三拍都没人答，
                // 这个问题就不再当“未结”催，避免长聊变成复读催稿。
                question.status = "dropped".into();
                if question.answer.trim().is_empty() {
                    question.answer = "未回答，已过期".into();
                }
            }
        }
        self.audit_threads(&round_text, target);
        let mut contradictions = Vec::new();
        for question in self.open_questions.iter().filter(|question| {
            question.status == "answered"
                && question.asked_turn == target
                && !is_evasive(&question.answer)
        }) {
            for reply in &replies {
                let text = reply.mes.trim();
                if text.is_empty() || !is_evasive(text) {
                    continue;
                }
                if !shares_question_term(&question.text, text) {
                    continue;
                }
                let speaker = speaker_name(reply);
                contradictions.push(format!(
                    "{speaker}说“{}”，但账本已经记录：{}。下一轮必须改口或给出合理解释。",
                    clip(text, 48),
                    clip(&question.answer, 60)
                ));
            }
        }
        for text in contradictions {
            self.push_contradiction(text, target);
        }

        for reply in &replies {
            let text = reply.mes.trim();
            if text.is_empty() {
                continue;
            }
            let invented = self.invented_stage_terms(text);
            if !invented.is_empty() {
                if !self.uncertain_stage_mention(text) {
                    self.push_contradiction(
                        format!(
                            "{}把账本没有的地点或大事当成既成事实：{}。下一轮必须改成猜测、传闻或当场查证，不能继续把它当事实。",
                            speaker_name(reply),
                            invented.join("、")
                        ),
                        target,
                    );
                }
                continue;
            }
            let summary = summarize_line(text);
            if !summary.is_empty() {
                let fact = format!("{}：{}", speaker_name(reply), summary);
                if !self.facts.iter().any(|known| known.ends_with(&summary)) {
                    self.facts.push(fact);
                }
            }
        }
        trim_vec(&mut self.facts, MAX_FACTS);

        // 这一拍提到过哪些原始冲突关键词；连续两拍没提就提醒。
        for term in &mut self.term_last_seen {
            if term_seen(&term.term, &round_text) {
                term.last_turn = target;
            }
        }

        self.detect_prop_handoff(&replies, target);
        self.resolve_implicit_take(&replies, target);
        self.detect_stage_drift(&replies, target);
        self.detect_role_confusion(&replies, target);
        self.detect_pov_drift(&replies, target);
        if let Some(user_message) = messages.get(start) {
            self.detect_user_action_duplication(user_message, &replies, target);
        }
        self.detect_unregistered_props(&replies, target);
        self.update_mood(&replies, target);
        self.record_openings(&replies, target);
        self.record_player_cause(messages, target, &replies);
        self.trim();
        self.last_turn = target;
    }

    /// 把一拍的“玩家要什么 → 台上发生了什么”写成因果边。
    /// 只记录公开回复，不把悄悄话和旁白当成角色行动。
    pub(crate) fn record_player_cause(
        &mut self,
        messages: &[ChatMessage],
        turn: usize,
        replies: &[&ChatMessage],
    ) {
        if self
            .causal
            .iter()
            .any(|beat| beat.turn == turn && beat.source == "player")
        {
            return;
        }
        let Some(start) = user_message_index(messages, turn) else {
            return;
        };
        let cause = clip(messages[start].mes.trim(), 110);
        if cause.is_empty() {
            return;
        }
        let mut actors = Vec::new();
        let mut effects = Vec::new();
        for reply in replies {
            let text = reply.mes.trim();
            if text.is_empty() {
                continue;
            }
            let speaker = speaker_name(reply);
            if !speaker.is_empty() && !actors.contains(&speaker) {
                actors.push(speaker.clone());
            }
            // 因果的“果”要同时保留动作和台词，不能像 facts 那样只取动作。
            effects.push(format!("{speaker}：{}", clip(text, 160)));
            if effects.len() >= 3 {
                break;
            }
        }
        let open_question = self
            .open_questions
            .iter()
            .find(|question| question.asked_turn == turn);
        // 只有玩家这一句本身在问事，才把“因”挂成待续。否则旧会话 seed
        // 带进来的历史问题会粘到一句陈述上，后面还会被别的回答误闭合。
        let cause_asks = extract_question(&cause).is_some();
        let status = if effects.is_empty()
            || (cause_asks && open_question.is_some_and(|question| question.status != "answered"))
        {
            "open"
        } else {
            "resolved"
        };
        self.causal.push(CausalBeat {
            turn,
            source: "player".into(),
            cause: clip(&cause, 120),
            effect: clip(&effects.join("；"), 360),
            actors,
            status: status.into(),
            from: "玩家".into(),
            to: String::new(),
            kind: "player".into(),
        });
        self.record_actor_links(turn, replies);
        trim_vec(&mut self.causal, MAX_CAUSAL);
    }
}
