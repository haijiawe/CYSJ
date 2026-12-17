//! 回合观察：种子、前回合审计、玩家因果、演员关联、私密消息、导演与场外计划。

use super::*;

impl SceneLedger {
    pub(super) fn seed(
        group: &Group,
        chat: &ChatFile,
        cards: &[(String, CharacterCard)],
        present: &[String],
    ) -> Self {
        let scene = chat.scene_state().unwrap_or_default();
        let premise = group
            .scenario
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .or_else(|| {
                group
                    .scene_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or(group.name.trim())
            .to_string();
        let location = if !scene.location.trim().is_empty() {
            scene.location.clone()
        } else {
            group
                .scene_name
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or(group.name.trim())
                .to_string()
        };
        let mut roles = Vec::new();
        for (_, card) in cards.iter().take(MAX_ROLES) {
            if let Some(role) = role_from_card(card) {
                roles.push(RoleFact {
                    name: card.name.trim().to_string(),
                    role,
                });
            }
        }
        let props = extract_props(cards);
        let mut seen_present = BTreeSet::new();
        let present = present
            .iter()
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .filter(|name| seen_present.insert(name.clone()))
            .collect::<Vec<_>>();
        let scene_anchor = group
            .scene_name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(location.as_str())
            .to_string();
        let mut ledger = Self {
            premise: clip(&premise, 300),
            // 时间已从叙事面移除：即使旧场景里还有时段，也不再带进账本。
            time: String::new(),
            location,
            present,
            roles,
            props,
            pov: if group.id.starts_with("single:") {
                "first".into()
            } else {
                String::new()
            },
            ..Default::default()
        };
        // 旧会话第一次升级到账本时，至少把最近一条玩家消息里的问题接住，
        // 避免从中间开始演就把上一拍的问题丢了。
        let last_user_turn = chat
            .messages
            .iter()
            .filter(|message| message.is_user)
            .count();
        if let Some(last_user) =
            chat.messages.iter().rev().find(|message| {
                message.is_user && !message.is_hidden() && is_public_message(message)
            })
            && let Some(question) = extract_question(&last_user.mes)
        {
            ledger.open_questions.push(OpenQuestion {
                text: question,
                asked_turn: last_user_turn.max(1),
                status: "open".into(),
                answer: String::new(),
            });
        }
        ledger.term_last_seen = premise_terms(&ledger.premise, &ledger.present)
            .into_iter()
            .filter(|term| !scene_anchor.contains(term) && !is_meta_term(term))
            .map(|term| TermSeen { term, last_turn: 1 })
            .collect();
        ledger
            .facts
            .push(format!("开场：{}", clip(&ledger.premise, 120)));
        // 开场不只记世界观，也要把“三个杀手”“三天后”“等我回来”这类
        // 先埋下的线登记下来。否则演员第一拍随口抛出的威胁，第二拍就忘了。
        let opening_text = cards
            .iter()
            .find_map(|(_, card)| {
                let text = card.first_mes.trim();
                (!text.is_empty()).then(|| text.to_string())
            })
            .or_else(|| {
                chat.messages
                    .first()
                    .filter(|message| {
                        !message.is_user && !message.is_hidden() && is_public_message(message)
                    })
                    .map(|message| message.mes.trim().to_string())
                    .filter(|text| !text.is_empty())
            });
        if let Some(opening) = opening_text {
            ledger.facts.push(format!("开场：{}", clip(&opening, 180)));
            // 开场里“把图纸拍到你胸口/把怀表捡起来”说明这件东西已经
            // 交到玩家手里，不能让账本继续记成角色随身携带。
            for prop in &mut ledger.props {
                if opening.contains(&prop.name) && opening_gives_to_player(&opening, &prop.name) {
                    prop.owner = "你".into();
                    prop.note = "开场交到玩家手里".into();
                }
            }
            for thread in extract_scene_threads(&opening, 1) {
                ledger.push_thread(thread);
            }
        }
        for thread in extract_scene_threads(&ledger.premise, 1) {
            ledger.push_thread(thread);
        }
        ledger.trim();
        ledger
    }

    /// 把上一拍的公开演员回复收进账本。旁白和私密消息不参与，
    /// 因为旁白是镜头、悄悄话不是公共事实。
    pub(super) fn audit_previous_round(&mut self, messages: &[ChatMessage], current_turn: usize) {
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
    pub(super) fn record_player_cause(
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

    /// 同拍里后面的角色如果接了前面角色的话，补一条角色→角色因果边。
    /// 没有显式 reply_to 时，用公开回复的相邻顺序近似“谁接了谁”，最多两条，
    /// 避免把同拍所有话都连成完全图。
    pub(super) fn record_actor_links(&mut self, turn: usize, replies: &[&ChatMessage]) {
        let spoken: Vec<(String, String)> = replies
            .iter()
            .filter_map(|reply| {
                let name = speaker_name(reply);
                let text = reply.mes.trim();
                (!name.trim().is_empty() && !text.is_empty()).then(|| (name, text.to_string()))
            })
            .collect();
        if spoken.len() < 2 {
            return;
        }
        for pair in spoken.windows(2).take(2) {
            let (from, cause) = &pair[0];
            let (to, effect) = &pair[1];
            if from == to {
                continue;
            }
            self.causal.push(CausalBeat {
                turn,
                source: "actor".into(),
                cause: clip(&format!("{from}：{cause}"), 140),
                effect: clip(&format!("{to}：{effect}"), 180),
                actors: vec![from.clone(), to.clone()],
                status: "resolved".into(),
                from: from.clone(),
                to: to.clone(),
                kind: "reaction".into(),
            });
        }
    }

    /// 悄悄话、私密回复只进入参与者的知识；不会变成公共事实。
    pub(super) fn record_private_messages(&mut self, messages: &[&ChatMessage], turn: usize) {
        for message in messages {
            let text = message.mes.trim();
            if text.is_empty() {
                continue;
            }
            let speaker = speaker_name(message);
            let mut owners: Vec<String> = message
                .extra
                .get("dimworld_earshot")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|item| !item.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            if let Some(target) = message
                .extra
                .get("dimworld_aside_to")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|target| !target.is_empty())
            {
                owners.push(target.to_string());
            }
            if !speaker.trim().is_empty() {
                owners.push(speaker.clone());
            }
            owners.sort();
            owners.dedup();
            if owners.is_empty() {
                continue;
            }
            let line = clip(&format!("{speaker}：{text}"), 160);
            if self
                .private_facts
                .iter()
                .any(|fact| fact.turn == turn && fact.text == line && fact.owners == owners)
            {
                continue;
            }
            self.private_facts.push(PrivateFact {
                text: line,
                owners,
                turn,
            });
        }
        trim_vec(&mut self.private_facts, MAX_PRIVATE_FACTS);
    }

    /// 导演的舞台动作也是一条因：它没有直接回答玩家，但改变了下一拍的条件。
    pub(super) fn observe_director(&mut self, chat: &ChatFile, turn: usize) {
        let Some(state) = chat
            .header
            .pointer(&format!(
                "/chat_metadata/{}",
                crate::director::DIRECTOR_STATE_KEY
            ))
            .and_then(Value::as_object)
        else {
            return;
        };
        let action_turn = state
            .get("last_action_turn")
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        if action_turn != turn {
            return;
        }
        let action = state
            .get("last_actions")
            .and_then(Value::as_array)
            .and_then(|actions| actions.last())
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if action.is_empty() || action == "no_op" {
            return;
        }
        if self
            .causal
            .iter()
            .any(|beat| beat.turn == turn && beat.source == "director")
        {
            return;
        }
        let effect = state
            .get("events")
            .and_then(Value::as_array)
            .and_then(|events| events.last())
            .and_then(Value::as_str)
            .or_else(|| {
                state
                    .get("scenes")
                    .and_then(Value::as_array)
                    .and_then(|scenes| scenes.last())
                    .and_then(|scene| scene.get("name"))
                    .and_then(Value::as_str)
            })
            .unwrap_or("")
            .trim()
            .to_string();
        self.causal.push(CausalBeat {
            turn,
            source: "director".into(),
            cause: clip(&format!("导演调度：{action}"), 80),
            effect: clip(&effect, 160),
            actors: Vec::new(),
            status: if effect.is_empty() {
                "open"
            } else {
                "resolved"
            }
            .into(),
            from: "导演".into(),
            to: String::new(),
            kind: "director".into(),
        });
        trim_vec(&mut self.causal, MAX_CAUSAL);
    }

    /// 把导演写下的暗线收成角色自己的当前计划。这样“没开口时在做什么”
    /// 不再只活一轮，而是能在下一拍被本人和导演继续读到。
    pub(super) fn observe_offscreen_plans(&mut self, chat: &ChatFile) {
        let Some(state) = chat
            .header
            .pointer(&format!(
                "/chat_metadata/{}",
                crate::director::DIRECTOR_STATE_KEY
            ))
            .and_then(Value::as_object)
        else {
            return;
        };
        let Some(items) = state.get("offscreen").and_then(Value::as_array) else {
            return;
        };
        for item in items {
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let action = item
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if name.is_empty() || action.is_empty() {
                continue;
            }
            let intent = item
                .get("intent")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let turn = item.get("turn").and_then(Value::as_u64).unwrap_or(0) as usize;
            if let Some(index) = self.plans.iter().position(|plan| plan.name == name) {
                let plan = &mut self.plans[index];
                if turn >= plan.updated_turn {
                    plan.current_step = clip(action, 160);
                    if !intent.is_empty() {
                        plan.goal = clip(intent, 160);
                    }
                    plan.status = "active".into();
                    plan.updated_turn = turn;
                }
            } else {
                self.plans.push(ActorPlan {
                    name: name.to_string(),
                    goal: clip(intent, 160),
                    current_step: clip(action, 160),
                    blocker: String::new(),
                    status: "active".into(),
                    updated_turn: turn,
                });
            }
        }
        trim_vec(&mut self.plans, MAX_PLANS);
    }

    pub(super) fn observe_user_input(&mut self, input: &str, turn: usize) {
        let text = input.trim();
        if text.is_empty() {
            return;
        }
        if let Some(stage) = stage_cue(text) {
            self.push_fact(stage);
        }
        if let Some(question) = extract_question(text) {
            let exists = self.open_questions.iter().any(|known| {
                known.text == question && (known.status == "open" || known.asked_turn == turn)
            });
            if !exists {
                self.open_questions.push(OpenQuestion {
                    text: question,
                    asked_turn: turn,
                    status: "open".into(),
                    answer: String::new(),
                });
            }
        }
        self.detect_user_action_conflicts(text, turn);
        self.trim();
    }

    /// 开场埋下的线有没有下文。被重新提到就更新 last_seen；明确来人、
    /// 解决、撤走或“不来了”才算闭合。没有下文超过两拍就进入 issues。
    pub(super) fn audit_threads(&mut self, text: &str, turn: usize) {
        for thread in &mut self.threads {
            if thread.status != "open" {
                continue;
            }
            let seen = thread
                .terms
                .iter()
                .any(|term| !term.is_empty() && text.contains(term));
            if seen {
                thread.last_seen = turn;
                if thread_is_resolved(text, thread) {
                    thread.status = "resolved".into();
                    thread.note = "后文已接住".into();
                }
            } else if turn.saturating_sub(thread.last_seen) >= THREAD_DROP_TURNS {
                thread.status = "dropped".into();
                thread.note = "长期没有下文，已搁置".into();
            }
        }
    }
}
