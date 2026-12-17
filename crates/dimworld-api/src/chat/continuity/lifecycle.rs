//! 账本读写、准备与维护：初始化、保存、刷新问题与裁剪。

use super::*;

impl SceneLedger {
    pub(crate) fn load(chat: &ChatFile) -> Option<Self> {
        chat.header
            .pointer(&format!("/chat_metadata/{LEDGER_KEY}"))
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .map(|mut ledger: Self| {
                // 旧账本可能存过时间，读回时清掉，避免它再被任何渲染路径捡起来。
                ledger.time.clear();
                ledger
            })
            .filter(|ledger: &Self| !ledger.is_empty())
    }

    pub(crate) fn save(&self, chat: &mut ChatFile) {
        if !chat.header.is_object() {
            chat.header = serde_json::json!({ "chat_metadata": {} });
        }
        let header = chat.header.as_object_mut().expect("header 已确保为对象");
        let metadata = header
            .entry("chat_metadata")
            .or_insert_with(|| serde_json::json!({}));
        if !metadata.is_object() {
            *metadata = serde_json::json!({});
        }
        let object = metadata
            .as_object_mut()
            .expect("chat_metadata 已确保为对象");
        if self.is_empty() {
            object.remove(LEDGER_KEY);
        } else {
            object.insert(
                LEDGER_KEY.into(),
                serde_json::to_value(self).unwrap_or(serde_json::json!({})),
            );
        }
    }

    /// 把账本里的地点同步到用户可编辑的场景快照，避免演员同时看到
    /// 两份互相打架的地点。时间已从叙事面移除，不再回写场景。
    pub(crate) fn apply_to_chat(&self, chat: &mut ChatFile) {
        let mut scene = chat.scene_state().unwrap_or_default();
        let had_legacy_time = scene.day.is_some()
            || !scene.time_of_day.trim().is_empty()
            || !scene.weather.trim().is_empty()
            || !scene.location_weather.is_empty()
            || scene.clock_minutes > 0;
        scene.day = None;
        scene.time_of_day.clear();
        scene.weather.clear();
        scene.location_weather.clear();
        scene.clock_minutes = 0;
        let location = self.location.trim();
        let mut changed = had_legacy_time;
        if !location.is_empty() && location != "未标注" && scene.location != self.location {
            scene.location = self.location.clone();
            changed = true;
        }
        if changed {
            scene.updated_at_ms = dimworld_store::current_time_ms();
            chat.set_scene_state(&scene);
        }
        self.save(chat);
    }

    /// 场景快照是用户可直接编辑的权威入口；账本只在它缺失时兜底。
    /// 这样手动把地点改到“旧巷道”后，下一拍不会被账本里的旧地点覆盖。
    pub(super) fn sync_scene_from_chat(&mut self, chat: &ChatFile) {
        let Some(scene) = chat.scene_state() else {
            return;
        };
        let location = scene.location.trim();
        if !location.is_empty() && location != "未标注" {
            self.location = location.to_string();
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.premise.trim().is_empty()
            && self.location.trim().is_empty()
            && self.present.is_empty()
            && self.roles.is_empty()
            && self.props.is_empty()
            && self.facts.is_empty()
            && self.open_questions.is_empty()
            && self.threads.is_empty()
            && self.issues.is_empty()
            && self.contradictions.is_empty()
            && self.term_last_seen.is_empty()
            && self.causal.is_empty()
            && self.private_facts.is_empty()
            && self.plans.is_empty()
            && self.mood.intensity == 0
            && self.recent_openings.is_empty()
    }

    /// 每拍开口前的准备：先审计上一拍，再把玩家这一句里明确的问题
    /// 登记进来，最后重算这一拍必须修正的问题。
    pub(crate) fn prepare(
        group: &Group,
        chat: &ChatFile,
        cards: &[(String, CharacterCard)],
        present: &[String],
        user_input: &str,
        turn: usize,
        private: bool,
    ) -> Self {
        let mut ledger =
            Self::load(chat).unwrap_or_else(|| Self::seed(group, chat, cards, present));
        // 用户在场景面板里手动改了地点时，场景快照是权威的；账本不能
        // 拿旧的“未标注”或上一处地点把它盖回去。
        ledger.sync_scene_from_chat(chat);
        ledger.normalize_prop_aliases();
        ledger.audit_previous_round(&chat.messages, turn);
        if !private {
            ledger.observe_user_input(user_input, turn);
            ledger.observe_director(chat, turn);
        }
        ledger.observe_offscreen_plans(chat);
        ledger.refresh_issues(turn);
        ledger
    }

    /// 生成结束后再审计刚写进去的这一拍，让终局账本不会停在“上一拍”。
    /// `audit_previous_round` 的入参是“下一拍”，这里把 last_turn 回退一格，
    /// 借同一个审计路径处理当前拍；下一拍 prepare 会因为 last_turn 已推进而跳过。
    pub(crate) fn audit_latest_round(&mut self, messages: &[ChatMessage], turn: usize) {
        if turn <= 1 {
            return;
        }
        self.last_turn = turn.saturating_sub(2);
        self.audit_previous_round(messages, turn + 1);
    }

    pub(super) fn push_fact(&mut self, fact: String) {
        let fact = fact.trim().to_string();
        if fact.is_empty() || self.facts.iter().any(|known| known == &fact) {
            return;
        }
        self.facts.push(fact);
        trim_vec(&mut self.facts, MAX_FACTS);
    }

    pub(super) fn push_thread(&mut self, thread: SceneThread) {
        if thread.text.trim().is_empty() || thread.terms.is_empty() {
            return;
        }
        if self.threads.iter().any(|known| {
            known.text == thread.text
                || known
                    .terms
                    .iter()
                    .any(|term| thread.terms.iter().any(|other| other == term))
        }) {
            return;
        }
        self.threads.push(thread);
        trim_vec(&mut self.threads, MAX_THREADS);
    }

    pub(super) fn push_contradiction(&mut self, text: String, turn: usize) {
        let text = text.trim().to_string();
        if text.is_empty()
            || self
                .contradictions
                .iter()
                .any(|known| known.text == text && known.turn == turn)
        {
            return;
        }
        self.contradictions.push(Contradiction { text, turn });
        trim_vec(&mut self.contradictions, MAX_CONTRADICTIONS);
    }

    pub(crate) fn refresh_issues(&mut self, turn: usize) {
        // 账本只把最近三拍的硬冲突继续压给演员；更老的已经不可能再靠一句提示纠正，
        // 留着只会让每拍都背着一条旧账。
        self.contradictions
            .retain(|contradiction| contradiction.turn + 3 >= turn);
        let mut issues = Vec::new();
        for question in &self.open_questions {
            if question.status == "open" && question.asked_turn < turn {
                issues.push(format!(
                    "第{}轮的问题「{}」还没有正面回答。本轮必须有人给出明确答案，不能换话题或用动作带过。",
                    question.asked_turn, question.text
                ));
            }
        }
        // 开场埋的线：两拍没动静就提醒；不是要求每拍都答，而是不能消失。
        for thread in &self.threads {
            if thread.status != "open" {
                continue;
            }
            let gap = turn.saturating_sub(thread.last_seen);
            if gap >= THREAD_STALE_TURNS {
                issues.push(format!(
                    "开场埋下的线「{}」已经连续 {} 拍没有下文。这一拍至少让它有一个可见动静（人到了、数变了、有人提起），或让角色明确说明为什么还没来；不能当它不存在。",
                    clip(&thread.text, 60),
                    gap
                ));
            }
        }
        // 原始冲突关键词只在该提醒的那一拍提醒一次；连续 3/4 拍重复催
        // 会把长聊变成催稿单，也会让“账本问题”统计虚高。
        let mut drifted = self
            .term_last_seen
            .iter()
            .filter(|term| turn.saturating_sub(term.last_turn) == THREAD_STALE_TURNS)
            .filter(|term| !is_meta_term(&term.term))
            .collect::<Vec<_>>();
        drifted.sort_by_key(|term| term.last_turn);
        for term in drifted.into_iter().take(2) {
            issues.push(format!(
                "原始冲突里的「{}」已经连续 {} 轮没有被推进。本轮必须让它以可见方式重新进入对话，或明确说明为什么暂时搁置。",
                term.term,
                turn.saturating_sub(term.last_turn)
            ));
        }
        for contradiction in self
            .contradictions
            .iter()
            .filter(|item| item.turn + 1 >= turn)
        {
            if !issues.iter().any(|issue| issue == &contradiction.text) {
                issues.push(contradiction.text.clone());
            }
        }
        trim_vec(&mut issues, MAX_ISSUES);
        self.issues = issues;
    }
}
