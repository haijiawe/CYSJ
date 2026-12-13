//! 剧情锚点账本：把这一场不能丢的事实、未结问题、道具归属、时间地点
//! 和上一拍的连续性问题压成一份硬上下文，演员和旁白都只能在这个范围内接。
//!
//! 账本存在聊天 header 的 `chat_metadata.dimworld_scene_ledger`，跟着分支、
//! 导出和恢复一起走。它只记录公开舞台事实，不收录悄悄话和私密消息。

use std::collections::BTreeSet;

use dimworld_domain::{
    CharacterCard, ChatFile, ChatMessage, Group, expression_label, infer_emotion,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const LEDGER_KEY: &str = "dimworld_scene_ledger";
const MAX_FACTS: usize = 8;
const MAX_QUESTIONS: usize = 6;
const MAX_THREADS: usize = 4;
/// 开场埋下的威胁/数量/承诺连续这么多拍没人接，就提醒一次。
/// 不要求每拍都答，只要求别当它不存在。
const THREAD_STALE_TURNS: usize = 2;
/// 太久没人接的线不再无限催；长聊里角色可以明确搁置。
const THREAD_DROP_TURNS: usize = 6;
/// 一个问题连续这么多拍没有被正面回答，就从“未结”降为“过期”。
/// 长聊里玩家可能故意不接、角色也可能用行动带过；账本不能永远催。
const QUESTION_EXPIRY_TURNS: usize = 3;
const MAX_ISSUES: usize = 5;
const MAX_CONTRADICTIONS: usize = 8;
const MAX_TERMS: usize = 10;
const MAX_ROLES: usize = 8;
const MAX_PROPS: usize = 8;
const MAX_CAUSAL: usize = 16;
const MAX_PRIVATE_FACTS: usize = 12;
const MAX_PLANS: usize = 12;
/// 这场夜巡最容易把主线带偏的“丹房线”。账本没有这些地点/物件时，
/// 演员不能把它们当成既成事实；提到也只能是猜测、传闻或提议。
const STAGE_BREAK_TERMS: &[&str] = &["丹房", "丹炉", "残丹", "炉渣"];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct SceneLedger {
    /// 群场景的原始冲突；这是整场戏不能换掉的主线。
    pub premise: String,
    pub time: String,
    pub location: String,
    pub present: Vec<String>,
    pub roles: Vec<RoleFact>,
    pub props: Vec<PropFact>,
    /// 最近几拍已经发生、不能改口的公开事实。
    pub facts: Vec<String>,
    pub open_questions: Vec<OpenQuestion>,
    /// 开场/首轮埋下的威胁、数量、承诺。和 open_questions 的区别是：
    /// 问题由玩家提出，线由舞台先埋；线不需要“回答”，只需要有下文。
    pub threads: Vec<SceneThread>,
    /// 这一拍要演员修正的连续性问题；每轮重算，不无限累积。
    pub issues: Vec<String>,
    /// 检测到的具体矛盾，保留一两轮供下一次开口修正。
    pub contradictions: Vec<Contradiction>,
    /// 原始冲突里的关键词，用来发现主线被丢掉。
    pub term_last_seen: Vec<TermSeen>,
    /// 每一拍的因果边：谁因为什么做了什么，后果有没有闭合。
    /// 和 facts 的区别是 facts 只记“发生了什么”，causal 记“为什么发生”。
    pub causal: Vec<CausalBeat>,
    /// 只在少数人之间成立的事实：悄悄话、私密回复。演员只看到自己
    /// 听见/参与的那几条，导演能看到全部用于调度。
    pub private_facts: Vec<PrivateFact>,
    /// 角色自己的当前计划：长期目标落到这一拍的具体步骤。
    pub plans: Vec<ActorPlan>,
    /// 单聊的叙事视角锁：first 表示“我”说自己、“你”说玩家。
    /// 群聊留空，由 ensemble 的场景视角契约管。
    pub pov: String,
    /// 单聊里持续的心情：上一拍的情绪会留到下一拍，不会每轮重置。
    pub mood: MoodState,
    /// 最近三拍的开头，用来发现“我+动作”的模板化节奏。
    pub recent_openings: Vec<Opening>,
    /// 已经审计到哪一轮的演员回复。
    pub last_turn: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct MoodState {
    /// 情绪 id，沿用表情差分的固定集合。
    pub label: String,
    /// 1–5；0 表示已经平复。
    pub intensity: u8,
    /// 这一拍是什么把情绪顶上来的。
    pub cause: String,
    pub last_turn: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Opening {
    /// 去掉空白后的前几个字，只用来判断开头节奏。
    pub text: String,
    pub turn: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct RoleFact {
    pub name: String,
    pub role: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct PropFact {
    pub name: String,
    pub owner: String,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct OpenQuestion {
    pub text: String,
    pub asked_turn: usize,
    /// open / answered / dropped
    pub status: String,
    pub answer: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct SceneThread {
    /// 开场原话的短摘录，让演员知道“是哪条线”。
    pub text: String,
    /// 用来判断后文有没有接住的词：数量词、动作词、对象名。
    pub terms: Vec<String>,
    pub opened_turn: usize,
    pub last_seen: usize,
    /// open / resolved / dropped
    pub status: String,
    pub note: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Contradiction {
    pub text: String,
    pub turn: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct TermSeen {
    pub term: String,
    pub last_turn: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct CausalBeat {
    pub turn: usize,
    /// player / director / actor
    pub source: String,
    /// 触发原因：玩家这一句要什么，或导演这一步在铺什么。
    pub cause: String,
    /// 已经发生的可观察后果；空表示因果还没落地。
    pub effect: String,
    pub actors: Vec<String>,
    /// open / resolved。open 表示问题没答、后果未闭合，下一拍要接。
    pub status: String,
    /// 角色间因果的起点和终点；玩家/导演边留空。
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    /// player / director / reaction / action；旧记录为空时按 source 解释。
    #[serde(default)]
    pub kind: String,
}

/// 只在部分角色之间成立的事实。`owners` 存角色 id 或名字，渲染时两者都匹配。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct PrivateFact {
    pub text: String,
    pub owners: Vec<String>,
    pub turn: usize,
}

/// 角色当前计划：长期目标在某一拍的具体步骤、卡点和状态。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct ActorPlan {
    pub name: String,
    pub goal: String,
    pub current_step: String,
    pub blocker: String,
    /// active / done / paused
    pub status: String,
    pub updated_turn: usize,
}

impl SceneLedger {
    pub(crate) fn load(chat: &ChatFile) -> Option<Self> {
        chat.header
            .pointer(&format!("/chat_metadata/{LEDGER_KEY}"))
            .and_then(|value| serde_json::from_value(value.clone()).ok())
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

    /// 把账本里的时间/地点同步到用户可编辑的场景快照，避免演员同时看到
    /// “当前场景状态：夜里”和“账本：天亮”两份互相打架的事实。
    pub(crate) fn apply_to_chat(&self, chat: &mut ChatFile) {
        let mut scene = chat.scene_state().unwrap_or_default();
        if !self.time.trim().is_empty() && self.time.trim() != "未标注" {
            scene.time_of_day = self.time.clone();
        }
        if !self.location.trim().is_empty() && self.location.trim() != "未标注" {
            scene.location = self.location.clone();
        }
        if !self.time.trim().is_empty() || !self.location.trim().is_empty() {
            scene.updated_at_ms = dimworld_store::current_time_ms();
            chat.set_scene_state(&scene);
        }
        self.save(chat);
    }

    /// 场景快照是用户可直接编辑的权威入口；账本只在它缺失时兜底。
    /// 这样手动把地点改到“旧巷道”后，下一拍不会被账本里的旧地点覆盖。
    fn sync_scene_from_chat(&mut self, chat: &ChatFile) {
        let Some(scene) = chat.scene_state() else {
            return;
        };
        let location = scene.location.trim();
        if !location.is_empty() && location != "未标注" {
            self.location = location.to_string();
        }
        let time = scene.time_of_day.trim();
        if !time.is_empty() && time != "未标注" {
            self.time = time.to_string();
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.premise.trim().is_empty()
            && self.time.trim().is_empty()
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

    /// 每拍开口前的准备：先审计上一拍，再把玩家这一句里明确的时间/问题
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
        // 用户在场景面板里手动改了地点/时间时，场景快照是权威的；账本不能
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

    fn seed(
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
            time: scene.time_of_day.trim().to_string(),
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
        // 旧会话第一次升级到账本时，至少把最近一条玩家消息里的问题、
        // 时间词接住，避免从中间开始演就把上一拍的问题丢了。
        let last_user_turn = chat
            .messages
            .iter()
            .filter(|message| message.is_user)
            .count();
        if let Some(last_user) =
            chat.messages.iter().rev().find(|message| {
                message.is_user && !message.is_hidden() && is_public_message(message)
            })
        {
            if let Some(question) = extract_question(&last_user.mes) {
                ledger.open_questions.push(OpenQuestion {
                    text: question,
                    asked_turn: last_user_turn.max(1),
                    status: "open".into(),
                    answer: String::new(),
                });
            }
            if let Some(cue) = time_cue(&last_user.mes) {
                ledger.time = cue;
            }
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
    fn audit_previous_round(&mut self, messages: &[ChatMessage], current_turn: usize) {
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
        self.detect_time_drift(&replies, target);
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
    fn record_player_cause(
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
    fn record_actor_links(&mut self, turn: usize, replies: &[&ChatMessage]) {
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
    fn record_private_messages(&mut self, messages: &[&ChatMessage], turn: usize) {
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
    fn observe_director(&mut self, chat: &ChatFile, turn: usize) {
        let Some(state) = chat
            .header
            .pointer(&format!(
                "/chat_metadata/{}",
                super::director::DIRECTOR_STATE_KEY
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
    fn observe_offscreen_plans(&mut self, chat: &ChatFile) {
        let Some(state) = chat
            .header
            .pointer(&format!(
                "/chat_metadata/{}",
                super::director::DIRECTOR_STATE_KEY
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

    fn observe_user_input(&mut self, input: &str, turn: usize) {
        let text = input.trim();
        if text.is_empty() {
            return;
        }
        if let Some(cue) = time_cue(text) {
            self.time = cue.clone();
            self.push_fact(format!("时间推进：{cue}"));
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
    fn audit_threads(&mut self, text: &str, turn: usize) {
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

    /// 用户这一句自称“把图纸卷起来/拿起怀表”时，先看账本里这件东西
    /// 最后在谁手里。若在别人手里且用户没写“从/接过/借”，这一拍要先接住，
    /// 不能让角色当作玩家一直拿着。
    fn detect_user_action_conflicts(&mut self, input: &str, turn: usize) {
        for clause in input
            .split_inclusive(['。', '！', '？', '!', '?', '；', ';', '\n', '，', ','])
            .map(str::trim)
            .filter(|clause| !clause.is_empty())
        {
            if !clause.contains('我') || allows_item_transfer(clause) {
                continue;
            }
            let Some(item) = self.item_in_clause(clause) else {
                continue;
            };
            let ledger_holder = self
                .props
                .iter()
                .find(|prop| prop.name.trim() == item)
                .map(|prop| prop.owner.trim().to_string())
                .filter(|owner| !owner.is_empty());
            let Some(holder) = ledger_holder.or_else(|| self.item_holder(&item)) else {
                continue;
            };
            if holder == "你" || holder == "玩家" || holder.contains('你') {
                continue;
            }
            self.push_contradiction(
                format!(
                    "「{item}」账本最后在{holder}手里/身上；用户这一句却直接写“{}”。这一拍先接住：写{holder}把{item}交给玩家，或写玩家从{holder}手里接过；角色不能替玩家把东西卷走/拿走。",
                    clip(clause, 48)
                ),
                turn,
            );
        }
    }

    fn item_in_clause(&self, clause: &str) -> Option<String> {
        let mut candidates = self
            .props
            .iter()
            .map(|prop| prop.name.trim())
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>();
        // 常用舞台物件不一定写进角色卡的“随身道具”，但用户会直接操作它们。
        for item in [
            "图纸",
            "施工图",
            "怀表",
            "电源",
            "骨片",
            "守则",
            "货箱",
            "钥匙",
            "地图",
            "卷轴",
            "绳",
            "蛋",
            "报告",
            "封条",
            "矿灯",
        ] {
            if !candidates.contains(&item) {
                candidates.push(item);
            }
        }
        candidates
            .into_iter()
            .find(|item| clause.contains(*item))
            .map(str::to_string)
    }

    /// 从最近几条公开事实里推断物件最后在谁手里。只认“某人：……”或
    /// “交给/递给/塞给/拍到你”这类明确归属；模糊动作返回 None，不乱判。
    fn item_holder(&self, item: &str) -> Option<String> {
        for fact in self.facts.iter().rev() {
            if !fact.contains(item) {
                continue;
            }
            if [
                "给你",
                "到你",
                "递给你",
                "交给你",
                "塞给你",
                "拍到你",
                "还给你",
                "塞进你",
                "放进你",
                "你怀里",
                "你手里",
                "你身上",
            ]
            .iter()
            .any(|marker| fact.contains(marker))
            {
                return Some("你".into());
            }
            let Some((prefix, _)) = fact.split_once('：') else {
                continue;
            };
            let speaker = prefix.trim();
            if speaker.is_empty() || speaker == "开场" || speaker == "时间推进" {
                continue;
            }
            if self
                .present
                .iter()
                .any(|name| name.as_str() == speaker || speaker.contains(name.as_str()))
            {
                return Some(speaker.to_string());
            }
        }
        None
    }

    /// 玩家已经完成的“塞进/放进/收进”不能被角色再演一遍。
    /// 典型现场：玩家说“我把图纸塞进外套里侧”，角色又“从碎石底下抽出来塞进你外套”。
    fn detect_user_action_duplication(
        &mut self,
        user: &ChatMessage,
        replies: &[&ChatMessage],
        turn: usize,
    ) {
        let input = user.mes.trim();
        if !has_any_marker(input, &["塞进", "放进", "收进", "揣进", "藏进"]) {
            return;
        }
        for prop in self.props.clone() {
            let name = prop.name.trim();
            if name.is_empty() || !input.contains(name) {
                continue;
            }
            for reply in replies {
                let text = reply.mes.trim();
                if !text.contains(name) {
                    continue;
                }
                let took_out =
                    has_any_marker(text, &["抽出来", "拿出来", "摸出来", "掏出来", "翻出来"]);
                let put_back = has_any_marker(text, &["塞进", "放进", "收进", "揣进"]);
                if took_out && put_back {
                    self.push_contradiction(
                        format!(
                            "玩家这一句已经自己把「{name}」塞好；角色又把「{name}」抽出来/拿出来再塞一遍，重复了玩家已完成的动作。这一拍必须承认它已经在玩家那里，角色只能检查、按住或提醒，不能重做。"
                        ),
                        turn,
                    );
                    break;
                }
            }
        }
    }

    /// 只盯会明显破坏时代/场景质感的“现代道具”；账本没有来源就不能当既有道具用。
    fn detect_unregistered_props(&mut self, replies: &[&ChatMessage], turn: usize) {
        const SUSPECT_PROPS: &[&str] = &["手电筒"];
        for reply in replies {
            let text = reply.mes.trim();
            if text.is_empty() {
                continue;
            }
            for name in SUSPECT_PROPS {
                let registered = self.props.iter().any(|prop| prop.name.trim() == *name)
                    || self.facts.iter().any(|fact| fact.contains(name))
                    || self.premise.contains(name);
                if !registered && text.contains(name) {
                    self.push_contradiction(
                        format!(
                            "道具「{name}」没有来源：账本、角色卡和已发生事实里都没有它。不能把它当成既有道具使用；要么删掉，要么先写清楚谁从哪里拿出来的。"
                        ),
                        turn,
                    );
                }
            }
        }
    }

    /// 单聊视角锁：只有“我”和“你”，不能用没有名字的“他/她”指玩家或自己。
    /// 如果文本里出现了另一个有名字的人，就认为是在写第三人，不误判。
    /// 情绪不是每拍重置的标签：上一拍留下的心情会持续、衰减，
    /// 直到这一拍有新的刺激把它顶上去。
    fn update_mood(&mut self, replies: &[&ChatMessage], turn: usize) {
        let mut found: Option<(String, u8, String)> = None;
        for reply in replies {
            let text = reply.mes.trim();
            if text.is_empty() {
                continue;
            }
            let emotion = infer_emotion(text);
            if emotion == "neutral" {
                continue;
            }
            let intensity = mood_intensity(emotion, text);
            let cause = clip(&summarize_line(text), 70);
            found = Some((emotion.to_string(), intensity, cause));
            break;
        }
        if let Some((label, intensity, cause)) = found {
            let replace = self.mood.label != label || intensity >= self.mood.intensity;
            if replace {
                self.mood = MoodState {
                    label,
                    intensity,
                    cause,
                    last_turn: turn,
                };
            }
        } else if self.mood.intensity > 0 {
            let gap = turn.saturating_sub(self.mood.last_turn);
            if gap >= 2 {
                self.mood.intensity = self.mood.intensity.saturating_sub(1);
                if self.mood.intensity == 0 {
                    self.mood = MoodState::default();
                }
            }
        }
    }

    fn record_openings(&mut self, replies: &[&ChatMessage], turn: usize) {
        for reply in replies {
            let head: String = reply
                .mes
                .chars()
                .filter(|ch| !ch.is_whitespace())
                .take(6)
                .collect();
            if head.is_empty() {
                continue;
            }
            self.recent_openings.push(Opening { text: head, turn });
        }
        while self.recent_openings.len() > 3 {
            self.recent_openings.remove(0);
        }
    }

    fn monotone_openings(&self) -> bool {
        self.recent_openings
            .iter()
            .filter(|opening| opening.text.starts_with('我'))
            .count()
            >= 2
    }

    fn repeated_openings(&self) -> bool {
        self.recent_openings.windows(2).any(|pair| {
            let left: Vec<char> = pair[0].text.chars().take(4).collect();
            let right: Vec<char> = pair[1].text.chars().take(4).collect();
            left.len() >= 4 && left == right
        })
    }

    fn detect_pov_drift(&mut self, replies: &[&ChatMessage], turn: usize) {
        if self.pov != "first" {
            return;
        }
        let Some(actor) = self.present.first().cloned() else {
            return;
        };
        let others = self
            .roles
            .iter()
            .filter(|role| role.name != actor)
            .map(|role| role.name.clone())
            .collect::<Vec<_>>();
        for reply in replies {
            let text = reply.mes.trim();
            if text.is_empty() {
                continue;
            }
            if others
                .iter()
                .any(|name| !name.is_empty() && text.contains(name.as_str()))
            {
                continue;
            }
            // “他们/她们”里的“他/她”不是单数第三人称。先剥掉复数词，
            // 否则“给他们看”“等他们下井”会被“给他/等他”误判成
            // 把玩家写成第三人。
            let probe = text.replace("他们", "").replace("她们", "");
            let names_self = text.starts_with(actor.as_str())
                || text.contains(&format!("{actor}把"))
                || text.contains(&format!("{actor}从"))
                || text.contains(&format!("{actor}在"));
            // 单聊里玩家被写成“他/她”的典型句法：等他回话、看他一眼、
            // 伸向他、给他、他外套。只盯这些“把玩家当第三人”的搭配，
            // 避免把门外追兵、莉泽这类真实第三人一并误报。
            let player_as_third = [
                "等他",
                "看他",
                "对他",
                "向他",
                "给他",
                "问他",
                "找他",
                "跟他",
                "和他",
                "替他",
                "为他",
                "拉他",
                "推他",
                "拽他",
                "把他",
                "拿他",
                "按他",
                "他画",
                "他画的",
                "他做的",
                "看他",
                "对她",
                "向她",
                "给她",
                "问她",
                "找她",
                "跟她",
                "和她",
                "替她",
                "为她",
                "拉她",
                "推她",
                "拽她",
                "把她",
                "拿她",
                "按她",
                "她画",
                "她画的",
                "她做的",
                "他外套",
                "她外套",
                "他衣",
                "她衣",
                "他前襟",
                "她前襟",
                "他袖",
                "她袖",
                "他手",
                "她手",
                "他胳膊",
                "她胳膊",
                "他肩",
                "她肩",
                "他背",
                "她背",
                "他腰",
                "她腰",
                "他腿",
                "她腿",
                "他脚",
                "她脚",
            ]
            .iter()
            .any(|marker| probe.contains(marker));
            let strong_player_third = ["按他画", "他画的", "他做的", "按她画", "她画的", "她做的"]
                .iter()
                .any(|marker| probe.contains(marker));
            // 单聊里“他/她”也可能是工头、骑士、莉泽这些真实第三人。
            // 只要这段同时点名了一个本地第三人，就不把裸代词当成玩家。
            let local_third = [
                "工头",
                "工人",
                "矿工",
                "骑士",
                "守卫",
                "卫兵",
                "士兵",
                "手下",
                "莉泽",
                "老柯",
                "巡道",
                "追兵",
                "魔族",
                "审查官",
                "神父",
                "教会",
                "信使",
                "差役",
            ]
            .iter()
            .any(|name| text.contains(name));
            let third_pronoun = player_as_third;
            if names_self || strong_player_third || (third_pronoun && !local_third) {
                self.push_contradiction(
                    format!(
                        "单聊视角摇摆：这一拍用第三人称（{actor} / 她 / 他）写自己或玩家，或者整段没有“我”。下一拍必须从“我”的动作/身体/内心写起，玩家只用“你”；莉泽、工头、骑士这些真实第三人必须写名字，不能只写“她/他”。"
                    ),
                    turn,
                );
            }
        }
    }

    /// 玩家有时不写“从她手里接过”，直接写“我把图纸卷起来”；
    /// 只要角色这一拍承认纸已经不在自己身上（“内衬空了一块”“没按到纸”），
    /// 就把这条硬冲突消掉，并把归属改成玩家。不能把角色的“承认”继续当成没接住。
    fn resolve_implicit_take(&mut self, replies: &[&ChatMessage], turn: usize) {
        let mut resolved: Vec<(usize, String)> = Vec::new();
        for (index, contradiction) in self.contradictions.iter().enumerate() {
            if contradiction.turn != turn || !contradiction.text.contains("用户这一句却直接写")
            {
                continue;
            }
            let Some(item) = contradiction
                .text
                .split('「')
                .nth(1)
                .and_then(|rest| rest.split('」').next())
                .map(str::trim)
                .filter(|item| !item.is_empty())
            else {
                continue;
            };
            let acknowledged = replies.iter().any(|reply| {
                let text = reply.mes.trim();
                let mentions = text.contains(item)
                    || (item == "图纸" && text.contains("纸"))
                    || (item == "施工图" && text.contains("图"));
                mentions
                    && [
                        "空了一块",
                        "空着",
                        "没按到",
                        "不在",
                        "被你拿走",
                        "你拿走",
                        "拿走",
                        "接过",
                        "递给你",
                        "塞进你",
                        "放进你",
                        "交给你",
                        "给你",
                        "松手",
                        "你外套",
                        "你衣襟",
                        "你怀里",
                        "你身上",
                        "你手边",
                        "你面前",
                    ]
                    .iter()
                    .any(|marker| text.contains(marker))
            });
            if acknowledged {
                resolved.push((index, item.to_string()));
            }
        }
        for (index, item) in resolved.into_iter().rev() {
            self.set_prop_owner(&item, "你", format!("第{turn}轮玩家取走"));
            self.contradictions.remove(index);
        }
    }

    /// 图纸/施工图是同一件东西的两个叫法；更新归属时一起改，
    /// 避免玩家卷“图纸”时账本另一条“施工图”还挂在角色身上。
    fn set_prop_owner(&mut self, name: &str, owner: &str, note: String) {
        for item in &mut self.props {
            if prop_names_match(&item.name, name) {
                item.owner = owner.to_string();
                item.note = note.clone();
            }
        }
    }

    /// 旧账本可能把“图纸/施工图”分别记成不同归属；同一件东西不能有两个主人。
    /// 只要其中一个叫法已经归玩家，就统一归玩家，否则取第一个非空归属。
    fn normalize_prop_aliases(&mut self) {
        let names: Vec<String> = self.props.iter().map(|prop| prop.name.clone()).collect();
        for name in names {
            let matching: Vec<usize> = self
                .props
                .iter()
                .enumerate()
                .filter(|(_, prop)| prop_names_match(&prop.name, &name))
                .map(|(index, _)| index)
                .collect();
            if matching.len() < 2 {
                continue;
            }
            let owner = matching
                .iter()
                .map(|index| self.props[*index].owner.trim().to_string())
                .find(|owner| owner == "你")
                .or_else(|| {
                    matching
                        .iter()
                        .map(|index| self.props[*index].owner.trim().to_string())
                        .find(|owner| !owner.is_empty())
                });
            let Some(owner) = owner else {
                continue;
            };
            if matching
                .iter()
                .all(|index| self.props[*index].owner.trim() == owner)
            {
                continue;
            }
            for index in matching {
                self.props[index].owner = owner.clone();
                self.props[index].note = "别名同步".to_string();
            }
        }
    }

    /// 角色把道具明确递到玩家手里后，上一轮“用户直接拿走”的冲突已经解决，
    /// 不能让它继续挂在账本上拖到下一拍。
    fn clear_prop_user_take_conflicts(&mut self, name: &str) {
        let aliases: Vec<String> = self
            .props
            .iter()
            .filter(|prop| prop_names_match(&prop.name, name))
            .map(|prop| prop.name.clone())
            .collect();
        self.contradictions.retain(|conflict| {
            !(conflict.text.contains("账本最后在")
                && conflict.text.contains("用户这一句")
                && aliases
                    .iter()
                    .any(|alias| conflict.text.contains(&format!("「{alias}」"))))
        });
    }

    fn detect_prop_handoff(&mut self, replies: &[&ChatMessage], turn: usize) {
        for reply in replies {
            let text = reply.mes.trim();
            if text.is_empty() {
                continue;
            }
            let giver = speaker_name(reply);
            for index in 0..self.props.len() {
                let prop = self.props[index].clone();
                if prop.owner.trim().is_empty() {
                    continue;
                }
                // 同一件道具可能有口语别名（矿灯常被叫“灯绳/提灯”），
                // 也可能一段里出现多次。取最后一次提及，才能让
                // “从他手里抽过……再塞回你手里”落到正确的归属。
                let Some((pos, len)) = prop_mention_pos(text, &prop.name) else {
                    continue;
                };
                // 只从这件道具最后一次出现的位置往后找接收者，避免同一段里
                // “图纸往你手里一塞……矿灯往洞内推”把矿灯也算成给玩家。
                let after = &text[pos + len..];
                // 角色没有硬把东西“递回”，而是直接承认“被你摘走了”，
                // 这也算接住了玩家的动作；不能再把账本按旧归属压回去。
                if actor_accepts_user_take(after) {
                    self.set_prop_owner(&prop.name, "你", format!("第{turn}轮角色承认玩家拿走"));
                    self.clear_prop_user_take_conflicts(&prop.name);
                    continue;
                }
                let Some(target) = handoff_target(after, &self.present) else {
                    if actor_takes_prop(text, &prop.name)
                        && (prop.owner == "你"
                            || prop.owner == giver
                            || prop.owner.trim().is_empty())
                    {
                        self.set_prop_owner(&prop.name, &giver, format!("第{turn}轮由{giver}拿起"));
                    }
                    continue;
                };
                if target == giver {
                    continue;
                }
                if prop.owner == giver || prop.owner == "你" || prop.owner.trim().is_empty() {
                    // 持有者明确递出，才允许转移；玩家手里的东西被角色顺手拿起
                    // 也按“从玩家手里拿”处理，不再为这类自然动作额外报警。
                    self.set_prop_owner(
                        &prop.name,
                        &target,
                        format!("第{turn}轮由{giver}交给{target}"),
                    );
                    if target == "你" {
                        self.clear_prop_user_take_conflicts(&prop.name);
                    }
                    self.push_fact(format!("{giver}把{}交给{target}", prop.name));
                } else if target != prop.owner {
                    self.push_contradiction(
                        format!(
                            "道具归属错误：{giver}把{}递给{target}，但账本记录{}属于{}。下一轮必须纠正，除非{}明确松手或同意。",
                            prop.name, prop.name, prop.owner, prop.owner
                        ),
                        turn,
                    );
                }
            }
        }
    }

    fn detect_time_drift(&mut self, replies: &[&ChatMessage], turn: usize) {
        let time_advanced = self.time.contains("亮")
            || self.time.contains("破晓")
            || self.time.contains("次日")
            || self.time.contains("入夜");
        for reply in replies {
            let text = reply.mes.trim();
            if text.is_empty() {
                continue;
            }
            let speaker = speaker_name(reply);
            if (text.contains("天亮了") || text.contains("天光大亮") || text.contains("破晓"))
                && !time_advanced
            {
                self.push_contradiction(
                    format!(
                        "{speaker}自行宣布天亮，但账本时间还是“{}”。时间推进要由玩家或场景事件确认，下一轮不能把天亮当成既定事实。",
                        if self.time.trim().is_empty() {
                            "未定"
                        } else {
                            self.time.trim()
                        }
                    ),
                    turn,
                );
            }
            if time_advanced
                && (text.contains("等天亮")
                    || text.contains("天亮前")
                    || text.contains("还没亮")
                    || text.contains("未亮"))
            {
                self.push_contradiction(
                    format!(
                        "账本时间已经是“{}”，不能再写“等天亮/还没亮”。下一轮要按天亮后的光线和行动演。",
                        self.time.trim()
                    ),
                    turn,
                );
            }
        }
    }

    fn detect_stage_drift(&mut self, replies: &[&ChatMessage], turn: usize) {
        let arrived = self
            .facts
            .iter()
            .any(|fact| fact.contains("已到") || fact.contains("已进") || fact.contains("已上"));
        if !arrived {
            return;
        }
        for reply in replies {
            let text = reply.mes.trim();
            if text.is_empty() {
                continue;
            }
            if (text.contains("等他们") || text.contains("等那") || text.contains("还没到"))
                && (text.contains("靠近")
                    || text.contains("提近")
                    || text.contains("过来")
                    || text.contains("进院"))
            {
                self.push_contradiction(
                    format!(
                        "{}还在写“等对方靠近”，但账本已经记录有人到场。下一轮要么写进院/上阶/问话，要么写主角迎出去，不能把到场的人继续停在路上。",
                        speaker_name(reply)
                    ),
                    turn,
                );
            }
        }
    }

    fn detect_role_confusion(&mut self, replies: &[&ChatMessage], turn: usize) {
        for reply in replies {
            let text = reply.mes.trim();
            if text.is_empty() || !text.contains("报个名") {
                continue;
            }
            let speaker = speaker_name(reply);
            let Some(role) = self
                .roles
                .iter()
                .find(|role| role.name == speaker)
                .map(|role| role.role.as_str())
            else {
                continue;
            };
            if role.contains("执事")
                || role.contains("领队")
                || role.contains("堂主")
                || role.contains("掌门")
                || role.contains("管事")
            {
                self.push_contradiction(
                    format!(
                        "{speaker}的身份是“{}”，却像外人一样让到场的人“报个名”。下一轮要按职责身份处置，不能把自己的职责推给外人。",
                        clip(role, 40)
                    ),
                    turn,
                );
            }
        }
    }

    fn known_stage_text(&self) -> String {
        let mut parts = vec![self.premise.clone(), self.location.clone()];
        parts.extend(self.present.iter().cloned());
        for role in &self.roles {
            parts.push(role.name.clone());
            parts.push(role.role.clone());
        }
        for prop in &self.props {
            parts.push(prop.name.clone());
            parts.push(prop.owner.clone());
        }
        parts.extend(
            [
                "门洞", "洞口", "洞内", "洞外", "石壁", "碎石", "坡顶", "旗角", "井口", "侧道",
            ]
            .iter()
            .map(|value| (*value).to_string()),
        );
        parts.extend(self.facts.iter().cloned());
        parts.join("\n")
    }

    /// 找出演员临时发明、但账本没有的地点/大事。返回空表示这一句
    /// 没有把新地点或不可逆事件当成既成事实。
    fn uncertain_stage_mention(&self, text: &str) -> bool {
        ["听说", "传闻", "没查过", "谁说的", "哪来的", "谣言", "凭空"]
            .iter()
            .any(|marker| text.contains(marker))
            || (text.contains("什么") && text.contains("炸"))
            || (text.contains("不得") && (text.contains("开炉") || text.contains("丹房")))
    }

    fn invented_stage_terms(&self, text: &str) -> Vec<String> {
        let known = self.known_stage_text();
        let mut terms = Vec::new();
        let mut push = |term: String| {
            if !term.trim().is_empty() && !terms.contains(&term) {
                terms.push(term);
            }
        };
        for term in STAGE_BREAK_TERMS {
            if text.contains(term) && !known.contains(term) {
                push((*term).to_string());
            }
        }
        for marker in ["炸", "爆炸", "死了", "尸体", "灭门", "血洗", "山崩", "地震"]
        {
            let Some(pos) = text.find(marker) else {
                continue;
            };
            if self.premise.contains(marker) {
                continue;
            }
            // “锈死了/卡死了/累死了”里的“死”是程度补语，不是死亡事件。
            // 前面的“都/也/已经”是停用字，noun_before 会截成单字，
            // 所以这里直接看标记前六个字里有没有机械或夸张补语。
            if marker == "死了" && is_figurative_death(&text[..pos]) {
                continue;
            }
            match noun_before(text, marker) {
                Some(noun) if !known.contains(&noun) && !looks_mechanical(&noun) => push(noun),
                Some(_) => {}
                None => push(marker.to_string()),
            }
        }
        let chars: Vec<char> = text.chars().collect();
        for (idx, ch) in chars.iter().enumerate() {
            if !matches!(
                ch,
                '房' | '殿' | '院' | '楼' | '阁' | '洞' | '谷' | '峰' | '堂'
            ) {
                continue;
            }
            let mut start = idx;
            while start > 0 && idx - start < 2 && is_han(chars[start - 1]) {
                start -= 1;
            }
            if idx - start == 0 {
                continue;
            }
            let noun: String = chars[start..=idx].iter().collect();
            if noun.chars().count() < 2
                || noun.chars().any(is_stop_char)
                || looks_action_prefix(&noun)
                || known.contains(&noun)
                || matches!(
                    noun.as_str(),
                    "矿洞"
                        | "矿道"
                        | "坑道"
                        | "巷道"
                        | "斜井"
                        | "竖井"
                        | "井口"
                        | "洞口"
                        | "掌子面"
                        | "工作面"
                )
            {
                continue;
            }
            push(noun);
        }
        terms
    }

    fn push_fact(&mut self, fact: String) {
        let fact = fact.trim().to_string();
        if fact.is_empty() || self.facts.iter().any(|known| known == &fact) {
            return;
        }
        self.facts.push(fact);
        trim_vec(&mut self.facts, MAX_FACTS);
    }

    fn push_thread(&mut self, thread: SceneThread) {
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

    fn push_contradiction(&mut self, text: String, turn: usize) {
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

    /// 演员提示词最前面的硬账本。只写这一场已经成立的事实，
    /// 不把角色私有记忆或未公开的悄悄话写进来。
    #[allow(dead_code)]
    pub(crate) fn render_for_actor(&self) -> String {
        self.render_for_actor_named("", "", false)
    }

    /// 悄悄话场景不把公共未结问题和连续性问题压给听众：
    /// 他们可以知道舞台事实，但不该在被低声问话时突然回答上一拍的公共问题。
    #[allow(dead_code)]
    pub(crate) fn render_for_actor_with(&self, private: bool) -> String {
        self.render_for_actor_named("", "", private)
    }

    /// 按角色过滤：公共事实之外，只给它本人知道的私密事实和与它有关的因果边。
    pub(crate) fn render_for_actor_named(
        &self,
        actor_id: &str,
        actor_name: &str,
        private: bool,
    ) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut lines = vec!["【剧情锚点账本｜硬事实，不可违背】".to_string()];
        if !self.premise.trim().is_empty() {
            lines.push(format!("原始冲突：{}", clip(&self.premise, 240)));
        }
        let when = [self.time.trim(), self.location.trim()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        if !when.is_empty() {
            lines.push(format!("时间/地点：{when}"));
        }
        if !self.present.is_empty() {
            lines.push(format!("在场：{}", self.present.join("、")));
        }
        if !self.roles.is_empty() {
            let roles = self
                .roles
                .iter()
                .map(|role| format!("{}—{}", role.name, role.role))
                .collect::<Vec<_>>()
                .join("；");
            lines.push(format!("身份：{roles}"));
        }
        if !self.props.is_empty() {
            let props = self
                .props
                .iter()
                .map(|prop| {
                    if prop.owner.trim().is_empty() {
                        prop.name.clone()
                    } else {
                        format!("{}—{}", prop.name, prop.owner)
                    }
                })
                .collect::<Vec<_>>()
                .join("；");
            lines.push(format!("道具归属：{props}"));
        }
        let known = self.known_stage_text();
        let missing = STAGE_BREAK_TERMS
            .iter()
            .filter(|term| !known.contains(**term))
            .copied()
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            lines.push(
                "账本没有的新地点、新物件和不可逆大事，不能当成既成事实；只能作为猜测、传闻或提议。"
                    .into(),
            );
        }
        if !self.facts.is_empty() {
            lines.push("已发生（只作提醒，细节以聊天记录为准）：".into());
            for fact in self.facts.iter().rev().take(6) {
                lines.push(format!("- {}", clip(fact, 90)));
            }
        }
        let open_threads = self
            .threads
            .iter()
            .filter(|thread| thread.status == "open")
            .rev()
            .take(3)
            .collect::<Vec<_>>();
        if !open_threads.is_empty() {
            lines.push("开场埋下、还没接的线（不能当它不存在）：".into());
            for thread in open_threads {
                lines.push(format!(
                    "- [第{}拍] {}（最近一次提到：第{}拍）",
                    thread.opened_turn,
                    clip(&thread.text, 96),
                    thread.last_seen
                ));
            }
        }
        if !actor_id.trim().is_empty() || !actor_name.trim().is_empty() {
            let known_private = self
                .private_facts
                .iter()
                .filter(|fact| {
                    fact.owners
                        .iter()
                        .any(|owner| owner == actor_id || owner == actor_name)
                })
                .rev()
                .take(4)
                .collect::<Vec<_>>();
            if !known_private.is_empty() {
                lines.push("你私下知道（别人未必知道，不要当众说破）：".into());
                for fact in known_private {
                    lines.push(format!("- {}", clip(&fact.text, 120)));
                }
            }
            if let Some(plan) = self
                .plans
                .iter()
                .find(|plan| plan.name == actor_name || plan.name == actor_id)
            {
                let mut plan_line = format!(
                    "你的当前计划：目标「{}」；这一步「{}」",
                    clip(&plan.goal, 80),
                    clip(&plan.current_step, 100)
                );
                if !plan.blocker.trim().is_empty() {
                    plan_line.push_str(&format!("；卡在「{}」", clip(&plan.blocker, 60)));
                }
                plan_line.push_str(&format!("；状态：{}", plan.status));
                lines.push(plan_line);
            }
        }
        let visible_causal = self
            .causal
            .iter()
            .filter(|beat| causal_visible_to(beat, actor_id, actor_name))
            .collect::<Vec<_>>();
        if !visible_causal.is_empty() {
            lines.push("因果链（最近几拍）：".into());
            for beat in visible_causal.iter().rev().take(4) {
                let status = if beat.status == "open" {
                    "待续"
                } else {
                    "已闭合"
                };
                let rel = if beat.kind == "reaction" && !beat.from.is_empty() {
                    format!("（{} → {}）", beat.from, beat.to)
                } else {
                    String::new()
                };
                lines.push(format!(
                    "- 第{}拍{}｜因：{} → 果：{}［{}］",
                    beat.turn,
                    rel,
                    clip(&beat.cause, 70),
                    if beat.effect.trim().is_empty() {
                        "还没落地"
                    } else {
                        beat.effect.as_str()
                    },
                    status
                ));
            }
        }
        if !private {
            let open = self
                .open_questions
                .iter()
                .filter(|question| question.status == "open")
                .collect::<Vec<_>>();
            if !open.is_empty() {
                lines.push("未结问题：".into());
                for question in open {
                    lines.push(format!(
                        "- [第{}轮] {} —— 本轮必须有人正面回答；不能换话题。",
                        question.asked_turn, question.text
                    ));
                }
            }
            if !self.issues.is_empty() {
                lines.push("上一拍连续性问题（必须修正）：".into());
                for issue in &self.issues {
                    lines.push(format!("- {}", clip(issue, 160)));
                }
            }
        }
        lines.push(
            "规则：只在这个账本范围内接；不改时间、地点、在场、道具归属；不替别人拿或递东西；职责内的事按身份处理；不知道就说不知道。"
                .into(),
        );
        clip(&lines.join("\n"), 2_400)
    }

    /// 单聊软账本：保留事实、因果、计划和未结问题，但不把“必须正面回答”
    /// 压给角色。单聊的强项是自由接话，账本只负责“别忘了、别改口”，
    /// 具体挡、拖、骗、走由角色自己选。
    pub(crate) fn render_for_single_actor(&self, actor_id: &str, actor_name: &str) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut lines = vec!["【剧情软账本｜记得住，不必逐条回答】".to_string()];
        if self.pov == "first" {
            lines.push(format!(
                "【视角｜硬约束】这一段由{actor_name}自己讲：动作、身体、内心全部用“我”；玩家用“你”。禁止用“{actor_name}”或“她/他”指自己；玩家绝不能写成“他/她/玩家/对方”，哪怕只是“等他回话/看他一眼/按他画的间距”也不行。莉泽、工头、骑士这些真实第三人第一次出现必须写名字，不能只写“她/他”。整段至少有一句以“我”作主语；但开场别固定用“我+动作”，优先声音、物件、环境、对方的动作或半句话。"
            ));
        }
        if self.mood.intensity > 0 && !self.mood.label.trim().is_empty() {
            lines.push(format!(
                "【情绪延续】你现在是「{}」（{}/5），因为：{}。这不是让你直接宣布情绪；让动作、语气、选择和回避把它带出来。没有新事件就不要突然平复。",
                expression_label(&self.mood.label),
                self.mood.intensity,
                clip(&self.mood.cause, 70)
            ));
        }
        if self.monotone_openings() {
            lines.push(
                "【开头节奏】最近三拍里有两拍都以“我+动作”开头。这一拍改从声音、物件、对方的动作、沉默或半句话进入；不要先写自己的身体。"
                    .into(),
            );
        }
        if self.repeated_openings() {
            lines.push(
                "【开头重复】最近两拍的开头几乎一样。这一拍必须换入口：先写听到/看到/碰到的东西，或直接说半句话，不要再用同一个身体动作起手。"
                    .into(),
            );
        }
        lines.push(
            "【人味约束】不要只解决玩家提出的问题；你可以拒绝、走神、护短、撒谎、提交换，或先做自己的事。每 5–8 拍至少让一次自己的目标和玩家目标冲突。"
                .into(),
        );
        lines.push("【口癖约束】“本公主”只在被戳中、撑面子或真得意时用；不要每段当标点。".into());
        lines.push(
            "【新道具】需要新道具时，先让它被看见来源；不能凭空把它当成既有道具使用。".into(),
        );
        lines.push(
            "【新线索】封蜡、印戳、绳结、单据这类线索第一次出现，先写角色怎么看见、摸到或闻到；不能一上来就断言它和旧物同源、同模、同一批。"
                .into(),
        );
        if !self.issues.is_empty() {
            lines.push("【这一拍必须先接住｜不能跳过】".into());
            for issue in self.issues.iter().rev().take(3) {
                lines.push(format!("- {}", clip(issue, 180)));
            }
        }
        if !self.premise.trim().is_empty() {
            lines.push(format!("这一场的原始冲突：{}", clip(&self.premise, 220)));
        }
        let when = [self.time.trim(), self.location.trim()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        if !when.is_empty() {
            lines.push(format!("时间/地点：{when}"));
        }
        if !self.facts.is_empty() {
            lines.push("已经发生、不能改口的事：".into());
            for fact in self.facts.iter().rev().take(5) {
                lines.push(format!("- {}", clip(fact, 90)));
            }
        }
        if self.pov == "first" {
            let open_threads = self
                .threads
                .iter()
                .filter(|thread| thread.status == "open")
                .rev()
                .take(3)
                .collect::<Vec<_>>();
            if !open_threads.is_empty() {
                lines.push("开场埋下、还没接的线（可以挡、拖、骗，但不能消失）：".into());
                for thread in open_threads {
                    lines.push(format!(
                        "- [第{}拍] {}（最近一次提到：第{}拍）",
                        thread.opened_turn,
                        clip(&thread.text, 96),
                        thread.last_seen
                    ));
                }
            }
        }
        let known_private = self
            .private_facts
            .iter()
            .filter(|fact| {
                fact.owners
                    .iter()
                    .any(|owner| owner == actor_id || owner == actor_name)
            })
            .rev()
            .take(3)
            .collect::<Vec<_>>();
        if !known_private.is_empty() {
            lines.push("你私下知道、别人未必知道的事：".into());
            for fact in known_private {
                lines.push(format!("- {}", clip(&fact.text, 110)));
            }
        }
        if let Some(plan) = self
            .plans
            .iter()
            .find(|plan| plan.name == actor_name || plan.name == actor_id)
        {
            let mut plan_line = format!(
                "你的长期目标：{}；这一拍在做：{}",
                clip(&plan.goal, 80),
                clip(&plan.current_step, 100)
            );
            if !plan.blocker.trim().is_empty() {
                plan_line.push_str(&format!("；卡在：{}", clip(&plan.blocker, 60)));
            }
            lines.push(plan_line);
        }
        let visible_causal = self
            .causal
            .iter()
            .filter(|beat| causal_visible_to(beat, actor_id, actor_name))
            .filter(|beat| beat.status == "open")
            .collect::<Vec<_>>();
        if !visible_causal.is_empty() {
            lines.push("还没落地的因果（至少让其中一条在这一拍有可见后果）：".into());
            for beat in visible_causal.iter().rev().take(3) {
                let rel = if beat.kind == "reaction" && !beat.from.is_empty() {
                    format!("（{} → {}）", beat.from, beat.to)
                } else {
                    String::new()
                };
                lines.push(format!(
                    "- 第{}拍{}｜因：{} → 果：{}",
                    beat.turn,
                    rel,
                    clip(&beat.cause, 70),
                    if beat.effect.trim().is_empty() {
                        "还没落地"
                    } else {
                        beat.effect.as_str()
                    }
                ));
            }
        }
        let open = self
            .open_questions
            .iter()
            .filter(|question| question.status == "open")
            .collect::<Vec<_>>();
        if !open.is_empty() {
            lines.push("还没结的问题（可以回避、撒谎、拖延；被追问时不能装作没听过）：".into());
            for question in open.iter().rev().take(4) {
                lines.push(format!(
                    "- [第{}轮] {}",
                    question.asked_turn,
                    clip(&question.text, 100)
                ));
            }
        }
        lines.push(
            "规则：账本只保证已经发生的事不改口；不要求逐条回答。你可以挡、拖、骗、走、动手、付代价，也可以先做自己的事；但被逼到门口的事不能当没发生。".into(),
        );
        clip(&lines.join("\n"), 2_800)
    }

    /// 旁白只拿舞台事实，不拿未结问题的答案，避免旁白替角色回答。
    pub(crate) fn render_for_narrator(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut parts = Vec::new();
        if !self.time.trim().is_empty() {
            parts.push(format!("时间：{}", self.time.trim()));
        }
        if !self.location.trim().is_empty() {
            parts.push(format!("地点：{}", self.location.trim()));
        }
        if !self.present.is_empty() {
            parts.push(format!("在场：{}", self.present.join("、")));
        }
        if !self.props.is_empty() {
            let props = self
                .props
                .iter()
                .filter(|prop| !prop.owner.trim().is_empty())
                .map(|prop| format!("{}—{}", prop.name, prop.owner))
                .collect::<Vec<_>>()
                .join("；");
            if !props.is_empty() {
                parts.push(format!("道具：{props}"));
            }
        }
        if !self.facts.is_empty() {
            parts.push(format!(
                "已发生：{}",
                self.facts
                    .iter()
                    .rev()
                    .take(4)
                    .map(|fact| clip(fact, 70))
                    .collect::<Vec<_>>()
                    .join("；")
            ));
        }
        let open_threads = self
            .threads
            .iter()
            .filter(|thread| thread.status == "open")
            .rev()
            .take(2)
            .collect::<Vec<_>>();
        if !open_threads.is_empty() {
            parts.push(format!(
                "开场埋线：{}",
                open_threads
                    .iter()
                    .map(|thread| clip(&thread.text, 60))
                    .collect::<Vec<_>>()
                    .join("；")
            ));
        }
        if !self.causal.is_empty() {
            parts.push(format!(
                "因果：{}",
                self.causal
                    .iter()
                    .rev()
                    .take(3)
                    .map(|beat| format!(
                        "{}→{}",
                        clip(&beat.cause, 40),
                        if beat.effect.trim().is_empty() {
                            "待落地"
                        } else {
                            beat.effect.as_str()
                        }
                    ))
                    .collect::<Vec<_>>()
                    .join("；")
            ));
        }
        let known = self.known_stage_text();
        let missing = STAGE_BREAK_TERMS
            .iter()
            .filter(|term| !known.contains(**term))
            .copied()
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            parts.push(
                "账本没有的新地点、新物件和不可逆大事，不能画成已存在；只能作为猜测或传闻。".into(),
            );
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!(
                "【场景账本｜只写这些事实的可见变化，不得改道具归属、时间地点】\n{}",
                parts.join("\n")
            )
        }
    }

    /// 给导演看的因果链：只要未闭合的因和最近后果，不要演员的私有约束。
    pub(crate) fn render_for_director(&self) -> String {
        if self.causal.is_empty()
            && self.facts.is_empty()
            && self.private_facts.is_empty()
            && self.plans.is_empty()
        {
            return String::new();
        }
        let mut lines = vec!["【场记因果链｜只作调度依据】".to_string()];
        for beat in self.causal.iter().rev().take(5) {
            let rel = if beat.kind == "reaction" && !beat.from.is_empty() {
                format!("（{} → {}）", beat.from, beat.to)
            } else {
                String::new()
            };
            lines.push(format!(
                "- 第{}拍{}｜因：{} → 果：{}［{}］",
                beat.turn,
                rel,
                clip(&beat.cause, 80),
                if beat.effect.trim().is_empty() {
                    "还没落地"
                } else {
                    beat.effect.as_str()
                },
                if beat.status == "open" {
                    "待续"
                } else {
                    "已闭合"
                }
            ));
        }
        if !self.plans.is_empty() {
            lines.push("角色当前计划：".into());
            for plan in self.plans.iter().take(8) {
                lines.push(format!(
                    "- {}：目标「{}」；这一步「{}」；{}",
                    plan.name,
                    clip(&plan.goal, 60),
                    clip(&plan.current_step, 80),
                    plan.status
                ));
            }
        }
        let open_threads = self
            .threads
            .iter()
            .filter(|thread| thread.status == "open")
            .rev()
            .take(3)
            .collect::<Vec<_>>();
        if !open_threads.is_empty() {
            lines.push("开场埋线（还没接）：".into());
            for thread in open_threads {
                lines.push(format!(
                    "- [第{}拍] {}（最近第{}拍）",
                    thread.opened_turn,
                    clip(&thread.text, 80),
                    thread.last_seen
                ));
            }
        }
        if !self.private_facts.is_empty() {
            lines.push("私密事实（只作调度，不要公开转述）：".into());
            for fact in self.private_facts.iter().rev().take(4) {
                lines.push(format!(
                    "- [{}] {}",
                    fact.owners.join("、"),
                    clip(&fact.text, 100)
                ));
            }
        }
        let open: Vec<&CausalBeat> = self
            .causal
            .iter()
            .filter(|beat| beat.status == "open")
            .collect();
        if !open.is_empty() {
            lines.push("未闭合的因：".into());
            for beat in open.iter().rev().take(3) {
                lines.push(format!(
                    "- 第{}拍「{}」还没有后果；这一拍要么推进它，要么明确搁置。",
                    beat.turn,
                    clip(&beat.cause, 60)
                ));
            }
        }
        clip(&lines.join("\n"), 1_600)
    }

    /// 场景面板只读快照。
    pub(crate) fn causal_json(&self) -> Vec<Value> {
        self.causal
            .iter()
            .map(|beat| {
                serde_json::json!({
                    "turn": beat.turn,
                    "source": beat.source,
                    "cause": beat.cause,
                    "effect": beat.effect,
                    "actors": beat.actors,
                    "status": beat.status,
                    "from": beat.from,
                    "to": beat.to,
                    "kind": beat.kind,
                })
            })
            .collect()
    }

    pub(crate) fn plans_json(&self) -> Vec<Value> {
        self.plans
            .iter()
            .map(|plan| {
                serde_json::json!({
                    "name": plan.name,
                    "goal": plan.goal,
                    "current_step": plan.current_step,
                    "blocker": plan.blocker,
                    "status": plan.status,
                    "updated_turn": plan.updated_turn,
                })
            })
            .collect()
    }

    /// 给单个演员的额外约束：他的身份，以及哪些道具不是他的。
    pub(crate) fn actor_constraints(&self, actor_name: &str) -> String {
        let name = actor_name.trim();
        if name.is_empty() {
            return String::new();
        }
        let mut lines = Vec::new();
        if let Some(role) = self.roles.iter().find(|role| role.name == name) {
            lines.push(format!(
                "你的身份：{}—{}。职责范围内的事按身份处理，不要像外人一样盘问自己人。",
                role.name, role.role
            ));
        }
        let owned = self
            .props
            .iter()
            .filter(|prop| prop.owner.trim() == name)
            .map(|prop| prop.name.clone())
            .collect::<Vec<_>>();
        if !owned.is_empty() {
            lines.push(format!(
                "你保管的道具：{}。它们在你手里/身上，不要写成别人拿着，也不要写成正抵着你自己。",
                owned.join("、")
            ));
        }
        let others = self
            .props
            .iter()
            .filter(|prop| !prop.owner.trim().is_empty() && prop.owner != name)
            .map(|prop| format!("{}（{}）", prop.name, prop.owner))
            .collect::<Vec<_>>();
        if !others.is_empty() {
            lines.push(format!(
                "不是你保管的道具：{}。要拿必须先写对方松手或同意，不能直接递给第三个人。",
                others.join("、")
            ));
        }
        if lines.is_empty() {
            String::new()
        } else {
            format!("[你的账本约束]\n{}", lines.join("\n"))
        }
    }

    pub(crate) fn has_blocking_issue(&self, turn: usize) -> bool {
        self.open_questions
            .iter()
            .any(|question| question.status == "open" && question.asked_turn < turn)
            || !self.issues.is_empty()
    }

    fn trim(&mut self) {
        trim_vec(&mut self.facts, MAX_FACTS);
        trim_vec(&mut self.open_questions, MAX_QUESTIONS);
        trim_vec(&mut self.threads, MAX_THREADS);
        trim_vec(&mut self.contradictions, MAX_CONTRADICTIONS);
        trim_vec(&mut self.term_last_seen, MAX_TERMS);
        trim_vec(&mut self.roles, MAX_ROLES);
        trim_vec(&mut self.props, MAX_PROPS);
        trim_vec(&mut self.causal, MAX_CAUSAL);
        trim_vec(&mut self.private_facts, MAX_PRIVATE_FACTS);
        trim_vec(&mut self.plans, MAX_PLANS);
    }
}

fn role_from_card(card: &CharacterCard) -> Option<String> {
    let text = card.description.trim();
    if text.is_empty() {
        return None;
    }
    let first = text
        .split(['。', '；', '，', '\n'])
        .next()
        .unwrap_or(text)
        .trim();
    if first.is_empty() {
        None
    } else {
        Some(clip(first, 50))
    }
}

/// 从角色卡里抽“某人随身带的东西”。只收明确带量词或随身位置的短语，
/// 不把“剑气”“剑眉”这类形容词误判成道具。
fn extract_props(cards: &[(String, CharacterCard)]) -> Vec<PropFact> {
    let mut found: Vec<(String, String)> = Vec::new();
    for (_, card) in cards {
        let owner = card.name.trim().to_string();
        if owner.is_empty() {
            continue;
        }
        let text = format!(
            "{}\n{}\n{}\n{}",
            card.description, card.personality, card.first_mes, card.scenario
        );
        for prop in props_in_text(&text) {
            if !found.iter().any(|(known, _)| known == &prop) {
                found.push((prop, owner.clone()));
            }
        }
    }
    found
        .into_iter()
        .take(MAX_PROPS)
        .map(|(name, owner)| PropFact {
            name,
            owner,
            note: String::new(),
        })
        .collect()
}

fn props_in_text(text: &str) -> Vec<String> {
    const KNOWN: &[&str] = &[
        "风灯",
        "令牌",
        "铁尺",
        "铜铃",
        "剑鞘",
        "药箱",
        "木剑",
        "佩剑",
        "长剑",
        "短剑",
        "玉扣",
        "玉佩",
        "玉牌",
        "符纸",
        "丹炉",
        "药炉",
        "阵盘",
        "罗盘",
        "拂尘",
        "戒尺",
        "灯笼",
        "手炉",
        "酒壶",
        "茶盏",
        "书卷",
        "剑谱",
        "图纸",
        "施工图",
        "怀表",
        "电源",
        "骨片",
        "守则",
        "货箱",
        "钥匙",
        "地图",
        "卷轴",
        "封条",
        "矿灯",
        "报告",
    ];
    let mut props = Vec::new();
    for prop in KNOWN {
        if text.contains(prop) && !props.iter().any(|known| known == prop) {
            props.push((*prop).to_string());
        }
    }
    props
}

fn premise_terms(premise: &str, present: &[String]) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    // 先抓“私藏魔修 / 藏着令牌 / 提着风灯”这类明确宾语；它们才是主线锚点。
    for marker in [
        "私藏", "藏着", "藏了", "偷了", "发现", "追杀", "护送", "守着", "护着", "押着",
    ] {
        let Some(pos) = premise.find(marker) else {
            continue;
        };
        let after = &premise[pos + marker.len()..];
        let object: String = after.chars().take_while(|ch| is_han(*ch)).take(4).collect();
        if object.chars().count() >= 2
            && !object.chars().any(is_stop_char)
            && !present
                .iter()
                .any(|name| name.contains(&object) || object.contains(name))
        {
            push_unique(&mut terms, object);
        }
    }
    // 其次补地点/器物类锚点。只收 3~4 字词，避免“律堂”“山门”这类
    // 过短的碎片把真正的主线词挤掉。
    const SUFFIXES: &[char] = &[
        '修', '鞘', '牌', '灯', '炉', '纹', '脉', '尺', '铃', '丹', '剑', '刀', '符', '阵', '魔',
        '妖', '鬼', '尸', '毒', '药', '书', '卷', '匣', '珠', '玉', '扣', '环', '佩', '印', '镜',
        '钟', '鼓', '旗', '幡', '图', '纸', '册', '团', '骨', '甲', '枪', '箭', '弓', '盾', '袍',
        '靴', '锁', '钥', '匙', '蛋',
    ];
    for run in premise.split(|ch: char| !is_han(ch)) {
        let chars: Vec<char> = run.chars().collect();
        for len in 3..=4 {
            for window in chars.windows(len) {
                let Some(last) = window.last() else {
                    continue;
                };
                if !SUFFIXES.contains(last) {
                    continue;
                }
                if window.first().copied().is_some_and(|ch| {
                    matches!(
                        ch,
                        '上' | '下'
                            | '进'
                            | '出'
                            | '在'
                            | '到'
                            | '从'
                            | '往'
                            | '朝'
                            | '把'
                            | '被'
                            | '让'
                            | '给'
                            | '对'
                            | '为'
                            | '和'
                            | '跟'
                            | '与'
                            | '一'
                            | '群'
                            | '些'
                            | '这'
                            | '那'
                            | '个'
                            | '有'
                            | '没'
                            | '不'
                            | '着'
                            | '抱'
                            | '护'
                            | '守'
                            | '抓'
                            | '拿'
                            | '提'
                            | '握'
                            | '捏'
                            | '带'
                            | '追'
                            | '杀'
                            | '救'
                            | '扶'
                            | '拽'
                            | '拖'
                            | '推'
                            | '拉'
                            | '背'
                            | '揣'
                            | '顶'
                            | '举'
                            | '捧'
                            | '搂'
                            | '夹'
                            | '踩'
                            | '踢'
                            | '挥'
                            | '指'
                            | '看'
                            | '望'
                            | '听'
                            | '闻'
                            | '咬'
                            | '吃'
                            | '喝'
                            | '睡'
                            | '坐'
                            | '站'
                            | '蹲'
                            | '趴'
                            | '躺'
                            | '跑'
                            | '走'
                            | '跳'
                            | '爬'
                            | '钻'
                            | '翻'
                            | '滚'
                            | '冲'
                            | '退'
                            | '躲'
                            | '塞'
                            | '插'
                            | '挂'
                            | '摘'
                            | '解'
                            | '撬'
                            | '拍'
                            | '敲'
                            | '砸'
                            | '甩'
                            | '抖'
                            | '擦'
                            | '抹'
                            | '裹'
                            | '缠'
                            | '绕'
                            | '系'
                            | '扣'
                    )
                }) {
                    continue;
                }
                let term: String = window.iter().collect();
                if term.chars().any(is_stop_char)
                    || term
                        .chars()
                        .any(|ch| matches!(ch, '魔' | '妖' | '鬼' | '尸' | '修'))
                    || present
                        .iter()
                        .any(|name| name.contains(&term) || term.contains(name))
                {
                    continue;
                }
                push_unique(&mut terms, term);
            }
        }
    }
    // 明确宾语优先；如果长词里已经包含了更短的主线词，只留短词。
    let mut result: Vec<String> = Vec::new();
    for term in terms {
        if result
            .iter()
            .any(|known| known.contains(&term) || term.contains(known))
        {
            continue;
        }
        result.push(term);
    }
    result.truncate(MAX_TERMS);
    result
}

fn push_unique(items: &mut Vec<String>, value: String) {
    if !value.trim().is_empty() && !items.iter().any(|known| known == &value) {
        items.push(value);
    }
}

fn user_message_index(messages: &[ChatMessage], turn: usize) -> Option<usize> {
    let mut count = 0;
    for (index, message) in messages.iter().enumerate() {
        if message.is_user {
            count += 1;
            if count == turn {
                return Some(index);
            }
        }
    }
    None
}

fn is_public_message(message: &ChatMessage) -> bool {
    if message.extra.get("dimworld_earshot").is_some() {
        return false;
    }
    !matches!(
        message.extra.get("visibility").and_then(Value::as_str),
        Some(value) if value != "public"
    )
}

fn speaker_name(message: &ChatMessage) -> String {
    let name = message.name.trim();
    if name.is_empty() {
        "角色".into()
    } else {
        name.into()
    }
}

fn mood_intensity(emotion: &str, text: &str) -> u8 {
    let base = match emotion {
        "laugh" | "angry" | "surprised" => 4,
        "shy" | "sad" => 3,
        _ => 2,
    };
    let exclamations = text.matches('！').count() + text.matches('!').count();
    let strong = [
        "一把", "猛地", "死死", "咬牙", "吼", "喊", "摔", "攥紧", "浑身",
    ]
    .iter()
    .filter(|marker| text.contains(**marker))
    .count();
    (base + (exclamations + strong).min(2) as u8).min(5)
}

fn summarize_line(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // 括号里的动作往往比台词更能说明站位变化；先取第一个完整动作。
    if let Some(start) = trimmed.find(['（', '('])
        && let Some(end) = trimmed[start..].find(['）', ')'])
    {
        let open = trimmed[start..].chars().next().unwrap_or('（');
        let inside = &trimmed[start + open.len_utf8()..start + end];
        if inside.chars().count() >= 4 {
            return clip(inside, 60);
        }
    }
    let first = trimmed
        .split(['。', '！', '？', '!', '?', '\n'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    clip(first, 60)
}

fn extract_question(text: &str) -> Option<String> {
    let clauses = text
        .split_inclusive(['。', '！', '？', '!', '?', '\n'])
        .map(str::trim)
        .filter(|clause| !clause.is_empty());
    let mut fallback = None;
    for clause in clauses {
        let has_mark = clause.contains('？') || clause.contains('?');
        let has_word = clause.contains("谁")
            || clause.contains("什么")
            || clause.contains("为什么")
            || clause.contains("怎么")
            || clause.contains("哪")
            || clause.contains("多少")
            || clause.contains("多久")
            || clause.contains("是不是")
            || clause.contains("有没有")
            || clause.contains("对不对")
            || clause.contains("能不能")
            || clause.contains("要不要");
        if has_mark || has_word {
            if has_mark {
                return Some(clip(clause.trim_end_matches(['？', '?']), 80) + "？");
            }
            let question = format!("{}？", clause.trim_end_matches(['。', '！', '!']));
            fallback.get_or_insert(clip(&question, 80));
        }
    }
    fallback
}

fn time_cue(text: &str) -> Option<String> {
    if text.contains("等天亮") || text.contains("天亮前") || text.contains("还没亮") {
        return None;
    }
    for (needle, value) in [
        ("天光大亮", "天光大亮"),
        ("天亮", "天亮"),
        ("破晓", "破晓"),
        ("第二天", "第二天"),
        ("次日", "次日"),
        ("入夜", "入夜"),
        ("天黑", "入夜"),
    ] {
        if text.contains(needle) {
            return Some(value.to_string());
        }
    }
    None
}

fn stage_cue(text: &str) -> Option<String> {
    for (needle, value) in [
        ("到廊口", "有人已到廊口"),
        ("到门口", "有人已到门口"),
        ("进院", "有人已进院"),
        ("上阶", "有人已上阶"),
        ("进殿", "有人已进殿"),
        ("走进", "有人已经走进场内"),
    ] {
        if text.contains(needle) {
            return Some(value.to_string());
        }
    }
    None
}

/// 角色承认玩家已经把东西拿走：“矿灯被你从我角上摘走了”。
/// 这与“递给你”一样是接住玩家的动作，只是角色没亲手交。
fn actor_accepts_user_take(text: &str) -> bool {
    let Some(pos) = text.find("被你") else {
        return false;
    };
    [
        "摘走", "拿走", "抢走", "夺走", "抽走", "收走", "顺走", "摸走",
    ]
    .iter()
    .any(|verb| text[pos..].contains(verb))
}

fn actor_takes_prop(text: &str, item: &str) -> bool {
    let mut markers = vec![format!("把{item}"), format!("将{item}")];
    // “她把图纸捞起来”里的“她”不是名字，仍按说话人自己处理。
    markers.push(format!("{item}捞"));
    markers.push(format!("{item}拿"));
    markers.push(format!("{item}卷"));
    if !markers.iter().any(|marker| text.contains(marker)) {
        return false;
    }
    [
        "捞", "拿", "抓", "卷", "收", "揣", "别", "捡", "拾", "抽", "夺", "塞", "放", "按", "捏",
        "提", "抱", "夹", "摘", "拍", "甩", "墩",
    ]
    .iter()
    .any(|verb| text.contains(verb))
}

fn handoff_target(text: &str, present: &[String]) -> Option<String> {
    // “拍在碎石上/铺在你面前”是把东西摊到玩家可用的工作面上，
    // 不等于还攥在自己手里；后面玩家接着画、接着拿就不该再报冲突。
    if ["拍在", "铺在", "摊在", "放在"]
        .iter()
        .any(|verb| text.contains(verb))
        && ["碎石上", "石面上", "你面前", "你手边"]
            .iter()
            .any(|spot| text.contains(spot))
    {
        return Some("你".into());
    }
    // “往你手边推/往你怀里塞”没有“递给/塞进”这种固定搭配，但语义上
    // 已经把东西交到玩家跟前；先认这一类朝向玩家的动作。
    if ["往你", "到你", "给你", "朝你"]
        .iter()
        .any(|marker| text.contains(marker))
        && ["推", "递", "塞", "放", "送", "按", "挪", "甩", "拍", "交"]
            .iter()
            .any(|verb| text.contains(verb))
    {
        return Some("你".into());
    }
    let verbs = [
        "递给", "交给", "塞给", "抛给", "扔给", "送到", "塞进", "放进", "拍到", "拍给", "甩给",
        "推到", "推给", "放到", "按到", "按给", "放在", "摆在", "铺在", "摊在", "拍在", "塞回",
        "递回", "放回", "交回",
    ];
    for verb in verbs {
        let Some(pos) = text.find(verb) else {
            continue;
        };
        let after = &text[pos + verb.len()..];
        let rest = after.trim_start();
        // 只认这个动作后面紧跟的一小句。否则“塞进怀里……冲工人喊”
        // 会把后面提到的工人误当成接收者。
        let clause = rest
            .split(['。', '，', '！', '？', '；', ';', '\n', '、'])
            .next()
            .unwrap_or(rest);
        if clause.starts_with('你') {
            return Some("你".into());
        }
        for name in present {
            if clause.starts_with(name) {
                return Some(name.clone());
            }
        }
        // 没有名字的临时第三人（工人/守卫/侍从）也要能记账，否则道具
        // 会一直挂在说话人身上，下一拍用户再拿就被误判。
        for label in [
            "魔族工人",
            "矮个子工人",
            "工人",
            "守卫",
            "士兵",
            "侍从",
            "护卫",
            "随从",
            "旁人",
        ] {
            if clause.contains(label) {
                return Some(label.into());
            }
        }
    }
    None
}

fn noun_before(text: &str, marker: &str) -> Option<String> {
    let pos = text.find(marker)?;
    let chars: Vec<char> = text[..pos].chars().collect();
    let mut start = chars.len();
    while start > 0 && chars.len() - start < 3 {
        let ch = chars[start - 1];
        if !is_han(ch) || is_stop_char(ch) {
            break;
        }
        start -= 1;
    }
    let noun: String = chars[start..].iter().collect();
    if noun.chars().count() >= 2 {
        Some(noun)
    } else {
        None
    }
}

fn prop_names_match(a: &str, b: &str) -> bool {
    a == b || matches!((a, b), ("施工图", "图纸") | ("图纸", "施工图"))
}

/// 道具的口语别名只用于“确认这一段在说它”，不改账本名。
/// 返回最后一次提及的位置和实际写法的字节长度。
fn prop_mention_pos(text: &str, name: &str) -> Option<(usize, usize)> {
    if let Some(pos) = text.rfind(name) {
        return Some((pos, name.len()));
    }
    let aliases: &[&str] = match name {
        "矿灯" => &["灯绳", "提灯", "灯罩"],
        _ => &[],
    };
    for alias in aliases {
        if let Some(pos) = text.rfind(alias) {
            return Some((pos, alias.len()));
        }
    }
    None
}

fn term_seen(term: &str, text: &str) -> bool {
    if text.contains(term) {
        return true;
    }
    match term {
        "魔修" => ["魔气", "魔道", "魔息", "私藏", "暗处那个", "后心底下"]
            .iter()
            .any(|alias| text.contains(alias)),
        "戒律堂" => text.contains("戒律"),
        // 施工图和图纸是同一件东西；玩家/角色常只用其中一种叫法。
        "施工图" => text.contains("图纸"),
        // 骑士团这条线在场景里常被说成“骑士”“莉泽”“巡道队”，不能只认全称。
        "骑士团" => ["骑士", "莉泽", "巡道", "教会", "守卫"]
            .iter()
            .any(|alias| text.contains(alias)),
        _ => false,
    }
}

/// “能不能堵住”经常只回答一个“堵”；去掉趋向/结果补语后再匹配，
/// 避免把明确答复当成没回答。
fn soft_term_match(term: &str, body: &str) -> bool {
    if body.contains(term) {
        return true;
    }
    [
        "住", "上", "下", "开", "掉", "死", "紧", "走", "进", "出", "回", "起", "过",
    ]
    .iter()
    .filter_map(|suffix| term.strip_suffix(suffix))
    .any(|base| !base.is_empty() && body.contains(base))
}

fn answer_in_replies(
    question: &OpenQuestion,
    replies: &[&ChatMessage],
    present: &[String],
) -> Option<String> {
    let text = question.text.trim();
    let wh_person = text.contains("谁") || text.contains("哪位");
    let perception = text.contains("听见")
        || text.contains("听到")
        || text.contains("看见")
        || text.contains("看到")
        || text.contains("知道");
    let yes_no = text.contains("吗")
        || text.contains("是不是")
        || text.contains("有没有")
        || text.contains("对不对")
        || text.contains("能不能")
        || text.contains("要不要")
        || perception;
    let how = text.contains("怎么") || text.contains("如何") || text.contains("打算");
    let why = text.contains("为什么") || text.contains("为何") || text.contains("原因");
    let what_did = text.contains("做了什么") || text.contains("做什么") || text.contains("干什么");
    let terms = question_terms(text);
    for reply in replies {
        let body = reply.mes.trim();
        if body.is_empty() {
            continue;
        }
        let evasive = is_evasive(body);
        let names_person = present.iter().any(|name| mentions_person(body, name));
        let explicit_self = body.contains("是我")
            || body.contains("我先")
            || body.contains("他先")
            || body.contains("她先")
            || body.contains("他先")
            || body.contains("她先");
        let motion = body.contains("先动")
            || body.contains("先走")
            || body.contains("先站")
            || body.contains("先退")
            || body.contains("先迈")
            || body.contains("先开口");
        if wh_person && motion && (names_person || explicit_self) {
            // 即使句子里有“没看清”，只要同时点名了谁先动，仍算答了；
            // 这句会进账本，后面再检查有没有别人改口。
            return Some(clip(body, 90));
        }
        if perception {
            // “听见了吗/看见了吗”这种感知问题，明确说“没听见/没看见”
            // 本身就是有效回答，不能再当成回避。
            let direct = ["听见", "听到", "看见", "看到", "知道"]
                .iter()
                .any(|verb| body.contains(verb));
            let negative = [
                "没听见",
                "没听到",
                "没看见",
                "没看到",
                "不知道",
                "没有听见",
                "没有看到",
            ]
            .iter()
            .any(|marker| body.contains(marker));
            if direct && (negative || body.chars().count() >= 8) {
                return Some(clip(body, 90));
            }
        }
        if why
            && !evasive
            && body.chars().count() >= 8
            && [
                "因为", "所以", "才", "免得", "怕", "总得", "不然", "还能", "得先",
            ]
            .iter()
            .any(|marker| body.contains(marker))
        {
            return Some(clip(body, 90));
        }
        if what_did
            && !evasive
            && (body.contains("他") || body.contains("她") || body.contains("我"))
            && body.chars().count() >= 8
        {
            return Some(clip(body, 90));
        }
        if how && !evasive && body.chars().count() >= 10 && has_action(body) {
            return Some(clip(body, 90));
        }
        if yes_no && !evasive {
            let stem = ["能不能", "会不会", "想不想", "要不要", "有没有"]
                .iter()
                .find_map(|marker| {
                    let pos = text.find(marker)?;
                    let after = &text[pos + marker.len()..];
                    after
                        .chars()
                        .find(|ch| is_han(*ch) && !is_stop_char(*ch))
                        .map(|ch| ch.to_string())
                });
            if let Some(stem) = stem
                && body.contains(&stem)
            {
                return Some(clip(body, 90));
            }
        }
        if yes_no && !evasive && terms.iter().any(|term| soft_term_match(term, body)) {
            return Some(clip(body, 90));
        }
        if !evasive
            && terms.iter().any(|term| soft_term_match(term, body))
            && (body.contains("是")
                || body.contains("不是")
                || body.contains("没有")
                || body.contains("在")
                || body.contains("有"))
        {
            return Some(clip(body, 90));
        }
    }
    None
}

fn mentions_person(body: &str, name: &str) -> bool {
    if body.contains(name) {
        return true;
    }
    let Some(first) = name.chars().next() else {
        return false;
    };
    [
        "师姐", "师兄", "师叔", "师伯", "师父", "师妹", "师弟", "前辈", "姑娘", "公子", "执事",
        "掌门", "长老", "道友",
    ]
    .iter()
    .any(|title| body.contains(&format!("{first}{title}")))
}

fn has_any_marker(text: &str, markers: &[&str]) -> bool {
    markers.iter().any(|marker| text.contains(marker))
}

fn has_action(text: &str) -> bool {
    [
        "我来", "我先", "先把", "先记", "先报", "先验", "先问", "先查", "先停", "先封", "要", "得",
        "让", "报", "记", "验", "封", "带", "守", "挡", "问", "领", "交", "按", "锁", "撤", "走",
        "退", "站", "开口", "应", "回", "备",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

fn shares_question_term(question: &str, body: &str) -> bool {
    question_terms(question)
        .iter()
        .any(|term| soft_term_match(term, body))
}

fn question_terms(question: &str) -> Vec<String> {
    let clean: String = question
        .chars()
        .filter(|ch| is_han(*ch))
        .collect::<String>();
    let chars: Vec<char> = clean.chars().collect();
    let mut terms = BTreeSet::new();
    for len in 2..=3 {
        for window in chars.windows(len) {
            let term: String = window.iter().collect();
            if term.chars().any(is_stop_char) {
                continue;
            }
            if matches!(
                term.as_str(),
                "刚才"
                    | "现在"
                    | "已经"
                    | "还是"
                    | "就是"
                    | "可是"
                    | "但是"
                    | "因为"
                    | "所以"
                    | "如果"
                    | "然后"
                    | "这样"
                    | "那样"
                    | "这里"
                    | "那里"
                    | "什么"
                    | "怎么"
                    | "多少"
                    | "多久"
                    | "是不是"
                    | "有没有"
                    | "对不对"
                    | "能不能"
                    | "要不要"
                    | "听见"
                    | "看见"
                    | "知道"
                    | "觉得"
                    | "认为"
            ) {
                continue;
            }
            terms.insert(term);
        }
    }
    terms.into_iter().take(10).collect()
}

fn is_evasive(text: &str) -> bool {
    [
        "没看清",
        "没看见",
        "没听到",
        "没听见",
        "不知道",
        "不记得",
        "说不清",
        "没注意",
        "没印象",
        "没听清",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

fn looks_mechanical(noun: &str) -> bool {
    [
        "轴", "轮", "卡", "杆", "泵", "阀", "管", "绳", "链", "钩", "锁", "钳", "锹", "镐", "锤",
        "锯", "车", "机", "表", "轨", "枕", "架", "板", "梁", "柱", "门", "窗", "锈", "裂", "坏",
        "碎", "断", "漏", "堵",
    ]
    .iter()
    .any(|suffix| noun.ends_with(suffix))
}

/// “X死了”是不是口语程度补语。只用于豁免“死了”这个标记，
/// 真正的“人死了/工人死了”仍要走事实检查。
fn is_figurative_death(prefix: &str) -> bool {
    const COMPLEMENTS: &[&str] = &[
        "锈", "卡", "堵", "锁", "裂", "断", "坏", "冻", "烧", "憋", "挤", "压", "累", "笑", "急",
        "吓", "气", "忙", "吵", "烦", "困", "馋", "撑",
    ];
    let tail: String = prefix.chars().rev().take(6).collect();
    COMPLEMENTS.iter().any(|word| tail.contains(word))
}

fn looks_action_prefix(noun: &str) -> bool {
    noun.contains('朝')
        || noun.contains('向')
        || noun.contains('往')
        || [
            "挡住", "堵住", "遮住", "拦住", "推开", "拉开", "走进", "走出", "进入", "退回", "来到",
            "靠近", "离开", "回到", "探进", "钻进", "跳进", "滚进", "落进", "看向", "望向",
        ]
        .iter()
        .any(|prefix| noun.starts_with(prefix))
}

fn is_han(ch: char) -> bool {
    matches!(ch, '\u{4e00}'..='\u{9fff}')
}

fn is_stop_char(ch: char) -> bool {
    matches!(
        ch,
        '你' | '我'
            | '他'
            | '她'
            | '它'
            | '们'
            | '的'
            | '了'
            | '吗'
            | '呢'
            | '吧'
            | '啊'
            | '这'
            | '那'
            | '是'
            | '在'
            | '有'
            | '没'
            | '不'
            | '就'
            | '都'
            | '也'
            | '还'
            | '又'
            | '和'
            | '跟'
            | '对'
            | '把'
            | '被'
            | '让'
            | '给'
            | '从'
            | '到'
            | '去'
            | '来'
            | '往'
            | '进'
            | '退'
            | '回'
            | '里'
            | '内'
            | '外'
            | '说'
            | '问'
            | '看'
            | '听'
            | '见'
            | '知'
            | '道'
            | '想'
            | '要'
            | '会'
            | '能'
            | '可'
            | '以'
            | '个'
            | '哪'
            | '谁'
            | '什'
            | '么'
            | '怎'
            | '为'
            | '多'
            | '少'
            | '几'
            | '久'
    )
}

fn causal_visible_to(beat: &CausalBeat, actor_id: &str, actor_name: &str) -> bool {
    if actor_id.trim().is_empty() && actor_name.trim().is_empty() {
        return true;
    }
    match beat.source.as_str() {
        "actor" => {
            beat.from == actor_name
                || beat.to == actor_name
                || beat.from == actor_id
                || beat.to == actor_id
        }
        "player" => {
            beat.actors.is_empty()
                || beat
                    .actors
                    .iter()
                    .any(|actor| actor == actor_name || actor == actor_id)
        }
        _ => true,
    }
}

fn clip(text: &str, max: usize) -> String {
    text.trim().chars().take(max).collect()
}

fn trim_vec<T>(items: &mut Vec<T>, max: usize) {
    if items.len() > max {
        let drain = items.len() - max;
        items.drain(0..drain);
    }
}

/// 开场/首段里高置信度的“埋线”：数量 + 威胁/未来动作。只抓这种组合，
/// 不把“一盏矿灯”“三块废铁”这种环境数量误当成剧情承诺。
fn extract_scene_threads(text: &str, turn: usize) -> Vec<SceneThread> {
    const MARKERS: &[&str] = &[
        "要杀",
        "追杀",
        "杀了你",
        "要你命",
        "来找",
        "会来",
        "等我",
        "三天",
        "今晚",
        "明天",
        "之后",
        "回头",
        "别走",
        "有人要",
        "不来了",
    ];
    let mut threads = Vec::new();
    for marker in MARKERS {
        let Some(pos) = text.find(marker) else {
            continue;
        };
        // 只认“这句话之后”的数量词。开场里常有“的一声”“一盏灯”，
        // 它们不是剧情线；零的“要杀你。三个”才是。
        let after = &text[pos..];
        let Some(count) = count_phrase(after) else {
            continue;
        };
        let Some(rel) = after.find(&count) else {
            continue;
        };
        let snippet = text_around(text, pos + rel, 24, 30);
        let terms = thread_terms(&snippet, &count);
        if terms.is_empty()
            || threads.iter().any(|known: &SceneThread| {
                known
                    .terms
                    .iter()
                    .any(|term| terms.iter().any(|other| other == term))
            })
        {
            continue;
        }
        threads.push(SceneThread {
            text: clip(&snippet, 120),
            terms,
            opened_turn: turn,
            last_seen: turn,
            status: "open".into(),
            note: String::new(),
        });
        if threads.len() >= MAX_THREADS {
            break;
        }
    }
    threads
}

fn text_around(text: &str, pos: usize, before: usize, after: usize) -> String {
    let start = text[..pos]
        .char_indices()
        .rev()
        .nth(before.saturating_sub(1))
        .map(|(index, _)| index)
        .unwrap_or(0);
    let end = text[pos..]
        .char_indices()
        .nth(after)
        .map(|(index, _)| pos + index)
        .unwrap_or(text.len());
    text[start..end].trim().to_string()
}

fn count_phrase(text: &str) -> Option<String> {
    const QUANTIFIERS: &[char] = &[
        '个', '名', '位', '人', '天', '日', '年', '次', '把', '条', '只', '件', '双', '步', '层',
        '支', '张', '块', '袋', '瓶', '颗', '枚', '盏', '声', '眼',
    ];
    let chars: Vec<char> = text.chars().collect();
    for (index, ch) in chars.iter().enumerate() {
        if !is_numeral(*ch) {
            continue;
        }
        let mut end = index + 1;
        while end < chars.len() && end <= index + 2 && is_numeral(chars[end]) {
            end += 1;
        }
        if end < chars.len() && QUANTIFIERS.contains(&chars[end]) {
            return Some(chars[index..=end].iter().collect());
        }
    }
    None
}

fn is_numeral(ch: char) -> bool {
    matches!(
        ch,
        '0'..='9'
            | '一'
            | '二'
            | '三'
            | '四'
            | '五'
            | '六'
            | '七'
            | '八'
            | '九'
            | '十'
            | '百'
            | '千'
            | '万'
            | '两'
            | '半'
    )
}

fn thread_terms(text: &str, count: &str) -> Vec<String> {
    let mut terms = vec![count.to_string()];
    let mut push = |term: &str| {
        let term = term.trim();
        if !term.is_empty() && !terms.iter().any(|known| known == term) {
            terms.push(term.to_string());
        }
    };
    // 数量后面的名词，例如“三个杀手”“三天后的追兵”。
    if let Some(pos) = text.find(count) {
        let after = &text[pos + count.len()..];
        let noun: String = after
            .chars()
            .skip_while(|ch| !is_han(*ch))
            .take_while(|ch| is_han(*ch))
            .take(2)
            .collect();
        if noun.chars().count() >= 2 {
            push(&noun);
        }
    }
    push("他们");
    // “三个”后面可能被写成“三串脚印/脚步声少一个”，数量词本身
    // 也要能把它重新拉回舞台，不能只认原句。
    if let Some(first) = count.chars().next()
        && is_numeral(first)
        && count.chars().count() > 1
    {
        push(&first.to_string());
    }
    push("少一");
    if text.contains("杀") {
        push("杀");
        push("杀手");
        push("脚步");
    }
    if text.contains("来") {
        push("来");
    }
    if text.contains("找") {
        push("找");
    }
    terms.truncate(6);
    terms
}

fn thread_is_resolved(text: &str, thread: &SceneThread) -> bool {
    let mentioned = thread
        .terms
        .iter()
        .any(|term| !term.is_empty() && text.contains(term));
    if !mentioned {
        return false;
    }
    [
        "来了",
        "到了",
        "近了",
        "快到了",
        "解决",
        "处理",
        "走了",
        "死了",
        "没来",
        "不来了",
        "撤了",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

fn allows_item_transfer(clause: &str) -> bool {
    [
        "从",
        "接过",
        "拿过",
        "借",
        "递给我",
        "给我",
        "还给我",
        "放回",
        "收进",
        "塞给我",
    ]
    .iter()
    .any(|marker| clause.contains(marker))
}

/// 这些词只属于“镜头外”的说法，不能当成剧情锚点去催角色。
fn is_meta_term(term: &str) -> bool {
    term.contains("主角") || term.contains("玩家") || term.contains("用户")
}

/// 开场里这件东西是不是明确交到玩家手里/让玩家拿起来。
fn opening_gives_to_player(text: &str, item: &str) -> bool {
    let Some(pos) = text.find(item) else {
        return false;
    };
    let window = text_around(text, pos, 8, 24);
    [
        "给你",
        "到你",
        "塞进你",
        "放进你",
        "拍到你",
        "捡起来",
        "拿起来",
    ]
    .iter()
    .any(|marker| window.contains(marker))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimworld_domain::{CharacterCard, ChatMessage, Group, SceneState};

    fn card(name: &str, description: &str) -> (String, CharacterCard) {
        (
            name.into(),
            CharacterCard {
                id: name.into(),
                name: name.into(),
                description: description.into(),
                ..Default::default()
            },
        )
    }

    fn group() -> Group {
        Group {
            name: "夜巡".into(),
            scene_name: Some("云海山门夜巡".into()),
            scenario: Some(
                "陆无咎发现你私藏魔修，剑鞘抵住你的后背；远处戒律堂的灯正在靠近。".into(),
            ),
            ..Default::default()
        }
    }

    fn user(text: &str) -> ChatMessage {
        ChatMessage::user("玩家", text)
    }

    fn actor(name: &str, text: &str) -> ChatMessage {
        ChatMessage::assistant(name, text)
    }

    #[test]
    fn ledger_seeds_premise_roles_and_props() {
        let cards = vec![
            card("陆无咎", "太玄剑宗内门首席，白衣，剑眉。剑鞘从不离身。"),
            card("沈照微", "太玄剑宗大师姐，冷艳。手里捏着一枚“征用”令牌。"),
            card(
                "何守拙",
                "戒律堂巡夜执事，左手提一盏蒙纱风灯，右手搭在腰间铁尺上。",
            ),
        ];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![user("你们谁先动？")],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into(), "沈照微".into(), "何守拙".into()],
            "你们谁先动？",
            1,
            false,
        );
        assert!(ledger.premise.contains("魔修"));
        assert!(ledger.roles.iter().any(|role| role.name == "何守拙"));
        assert!(
            ledger
                .props
                .iter()
                .any(|prop| prop.name == "风灯" && prop.owner == "何守拙")
        );
        assert!(
            ledger
                .props
                .iter()
                .any(|prop| prop.name == "令牌" && prop.owner == "沈照微")
        );
        assert!(
            ledger
                .open_questions
                .iter()
                .any(|q| q.text.contains("谁先动"))
        );
    }

    #[test]
    fn evasion_keeps_question_open_and_creates_issue() {
        let cards = vec![
            card("陆无咎", "太玄剑宗内门首席。"),
            card("沈照微", "太玄剑宗大师姐。"),
        ];
        let mut chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("你们谁先动？"),
                actor(
                    "陆无咎",
                    "我剑鞘没挪，谁先动我没看清——师叔，我眼睛一直盯着鞘尖。",
                ),
                actor("沈照微", "他说先别动。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into(), "沈照微".into()],
            "陆无咎，你刚才先做了什么？",
            2,
            false,
        );
        assert!(
            ledger
                .open_questions
                .iter()
                .any(|q| q.text.contains("谁先动") && q.status == "open")
        );
        assert!(ledger.issues.iter().any(|issue| issue.contains("谁先动")));
        // 再把问题写进下一拍的 user 消息，确认账本会带给演员。
        chat.messages.push(user("沈照微，你说谁先动的？"));
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into(), "沈照微".into()],
            "沈照微，你说谁先动的？",
            3,
            false,
        );
        assert!(ledger.render_for_actor().contains("谁先动"));
    }

    #[test]
    fn explicit_name_answer_resolves_question() {
        let cards = vec![
            card("陆无咎", "太玄剑宗内门首席。"),
            card("沈照微", "太玄剑宗大师姐。"),
        ];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("你们谁先动？"),
                actor("沈照微", "是我先动的。我朝东廊走了半步。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into(), "沈照微".into()],
            "陆无咎，你怎么看？",
            2,
            false,
        );
        let question = ledger
            .open_questions
            .iter()
            .find(|q| q.text.contains("谁先动"))
            .expect("问题应被记录");
        assert_eq!(question.status, "answered");
        assert!(question.answer.contains("我先动"));
    }

    #[test]
    fn summarize_fullwidth_parenthesis_does_not_panic() {
        assert_eq!(
            summarize_line("（侧过半张脸，声音压低）青玉扣？"),
            "侧过半张脸，声音压低"
        );
        assert_eq!(
            summarize_line("（铁尺在灯侧一磕）没听见。"),
            "铁尺在灯侧一磕"
        );
    }

    #[test]
    fn alias_answer_and_negative_perception_resolve() {
        let cards = vec![
            card("陆无咎", "太玄剑宗内门首席。"),
            card("沈照微", "太玄剑宗大师姐。"),
        ];
        let who_chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("灯影往东廊偏了半寸。你们谁先动？"),
                actor("沈照微", "先动的是沈师姐——她从暗处迈出来，手还按在剑柄上。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &who_chat,
            &cards,
            &["陆无咎".into(), "沈照微".into()],
            "陆无咎，你刚才看见谁先动？",
            2,
            false,
        );
        let question = ledger
            .open_questions
            .iter()
            .find(|q| q.text.contains("谁先动"))
            .expect("问题应被记录");
        assert_eq!(question.status, "answered");

        let heard_chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("沈照微，你听见我刚才对陆无咎低声说的话了吗？"),
                actor("沈照微", "没听见，只看见你嘴动了一下。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &heard_chat,
            &cards,
            &["陆无咎".into(), "沈照微".into()],
            "何守拙，你听见我刚才对陆无咎低声说的话了吗？",
            2,
            false,
        );
        let question = ledger
            .open_questions
            .iter()
            .find(|q| q.text.contains("听见"))
            .expect("问题应被记录");
        assert_eq!(question.status, "answered");
        assert!(question.answer.contains("没听见"));
    }

    #[test]
    fn negative_answer_is_not_reported_as_contradiction() {
        let cards = vec![
            card("陆无咎", "太玄剑宗内门首席。"),
            card("沈照微", "太玄剑宗大师姐。"),
        ];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("你们谁先动？"),
                actor("沈照微", "是我先动的。我朝东廊走了半步。"),
                user("沈照微，你听见我刚才对陆无咎低声说的话了吗？"),
                actor("沈照微", "没听见，你们俩低语我一个字没接到。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into(), "沈照微".into()],
            "沈照微，你看见陆无咎刚才做了什么？",
            3,
            false,
        );
        assert!(ledger.contradictions.is_empty());
        let question = ledger
            .open_questions
            .iter()
            .find(|q| q.text.contains("听见"))
            .expect("问题应被记录");
        assert_eq!(question.status, "answered");
    }

    #[test]
    fn why_question_accepts_reason() {
        let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("陆无咎，你刚才为什么先开口？"),
                actor("陆无咎", "人是我扣的，我不先报我的处置，师叔还能先问谁？"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into()],
            "天亮了。这件事你们打算怎么收场？",
            2,
            false,
        );
        let question = ledger
            .open_questions
            .iter()
            .find(|q| q.text.contains("为什么"))
            .expect("问题应被记录");
        assert_eq!(question.status, "answered");
    }

    #[test]
    fn what_did_question_accepts_action_description() {
        let cards = vec![
            card("陆无咎", "太玄剑宗内门首席。"),
            card("沈照微", "太玄剑宗大师姐。"),
        ];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("沈照微，你看见陆无咎刚才做了什么？"),
                actor("沈照微", "他做的是把剑先摆在明处，剑尖没离那人后心。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into(), "沈照微".into()],
            "天亮了。这件事你们打算怎么收场？",
            2,
            false,
        );
        let question = ledger
            .open_questions
            .iter()
            .find(|q| q.text.contains("做了什么"))
            .expect("问题应被记录");
        assert_eq!(question.status, "answered");
    }

    #[test]
    fn how_question_accepts_concrete_action() {
        let cards = vec![card("何守拙", "戒律堂巡夜执事。")];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("戒律堂的人到廊口了。你们怎么应对？"),
                actor(
                    "何守拙",
                    "“东廊的人，我领的。”我把风灯往阶前一压，“周铁栓、赵怀灯到了廊口就停步。”",
                ),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["何守拙".into()],
            "天亮了。这件事你们打算怎么收场？",
            2,
            false,
        );
        let question = ledger
            .open_questions
            .iter()
            .find(|q| q.text.contains("怎么应对"))
            .expect("问题应被记录");
        assert_eq!(question.status, "answered");
        assert!(question.answer.contains("我领的"));
    }

    #[test]
    fn invented_stage_is_flagged_and_not_recorded_as_fact() {
        let cards = vec![
            card("陆无咎", "太玄剑宗内门首席。"),
            card("沈照微", "太玄剑宗大师姐。"),
        ];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("灯影往东廊偏了半寸。你们谁先动？"),
                actor("陆无咎", "丹炉要炸，我先撤。"),
                actor("沈照微", "此人在丹房当值，炉炸了，人没跑。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into(), "沈照微".into()],
            "陆无咎，你刚才看见谁先动？",
            2,
            false,
        );
        assert!(
            ledger
                .contradictions
                .iter()
                .any(|item| item.text.contains("丹炉") || item.text.contains("丹房"))
        );
        assert!(
            ledger.facts.iter().all(|fact| !fact.contains("丹炉")
                && !fact.contains("丹房")
                && !fact.contains("炸"))
        );
    }

    #[test]
    fn rumor_about_new_stage_is_not_fact_or_contradiction() {
        let cards = vec![
            card("陆无咎", "太玄剑宗内门首席。"),
            card("沈照微", "太玄剑宗大师姐。"),
        ];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("灯影往东廊偏了半寸。你们谁先动？"),
                actor("陆无咎", "什么丹炉要炸？丹房今夜不得开炉。"),
                actor("沈照微", "丹房那事我是听说的，没查过。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into(), "沈照微".into()],
            "陆无咎，你刚才看见谁先动？",
            2,
            false,
        );
        assert!(ledger.contradictions.is_empty());
        assert!(
            ledger.facts.iter().all(|fact| !fact.contains("丹炉")
                && !fact.contains("丹房")
                && !fact.contains("炸"))
        );
    }

    #[test]
    fn missing_premise_term_becomes_issue_after_two_turns() {
        let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("你们谁先动？"),
                actor("陆无咎", "丹房的事待会儿说，现在别动。"),
                user("戒律堂的人到廊口了。"),
                actor("陆无咎", "廊口来了就按规矩来，我先报名字。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into()],
            "天亮了，你们怎么收场？",
            3,
            false,
        );
        assert!(
            ledger
                .issues
                .iter()
                .any(|issue| issue.contains("魔修") && issue.contains("连续"))
        );
    }

    #[test]
    fn non_owner_handoff_is_flagged() {
        let cards = vec![
            card("沈照微", "太玄剑宗大师姐。"),
            card("何守拙", "戒律堂巡夜执事，左手提一盏蒙纱风灯。"),
            card("陆无咎", "太玄剑宗内门首席。剑鞘从不离身。"),
        ];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("天亮了，怎么收场？"),
                actor("沈照微", "人我带走，账我认一半。风灯提起来递给陆无咎。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["沈照微".into(), "何守拙".into(), "陆无咎".into()],
            "你刚才做了什么？",
            2,
            false,
        );
        assert!(
            ledger
                .issues
                .iter()
                .any(|issue| issue.contains("风灯") && issue.contains("何守拙"))
        );
        assert!(
            ledger
                .actor_constraints("沈照微")
                .contains("风灯（何守拙）")
        );
        assert!(
            ledger
                .actor_constraints("陆无咎")
                .contains("不要写成正抵着你自己")
        );
    }

    #[test]
    fn time_cue_advances_ledger_and_renders() {
        let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![user("天亮了。你们怎么收场？")],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into()],
            "天亮了。你们怎么收场？",
            1,
            false,
        );
        assert_eq!(ledger.time, "天亮");
        assert!(ledger.render_for_actor().contains("时间/地点：天亮"));
        assert!(!ledger.render_for_actor().contains("等天亮"));
    }

    #[test]
    fn ledger_round_trips_through_chat_header() {
        let mut chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: Vec::new(),
            timing_len_hint: None,
        };
        let ledger = SceneLedger {
            premise: "私藏魔修".into(),
            time: "天亮".into(),
            present: vec!["陆无咎".into()],
            ..Default::default()
        };
        ledger.save(&mut chat);
        let loaded = SceneLedger::load(&chat).expect("账本应能读回");
        assert_eq!(loaded.premise, "私藏魔修");
        assert_eq!(loaded.time, "天亮");
        assert_eq!(loaded.present, vec!["陆无咎"]);
    }

    #[test]
    fn causal_chain_records_player_cause_and_actor_effect() {
        let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("你刚才为什么去丹房？"),
                actor("陆无咎", "我去丹房是为了查炉灰里那半枚残丹。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into()],
            "继续说。",
            2,
            false,
        );
        assert_eq!(ledger.causal.len(), 1);
        let beat = &ledger.causal[0];
        assert_eq!(beat.turn, 1);
        assert_eq!(beat.source, "player");
        assert!(beat.cause.contains("丹房"));
        assert!(beat.effect.contains("陆无咎"));
        assert_eq!(beat.status, "resolved");
        assert!(ledger.render_for_actor().contains("因果链"));
        assert!(ledger.render_for_director().contains("第1拍"));
    }

    #[test]
    fn actor_reactions_form_actor_to_actor_causal_edges() {
        let cards = vec![
            card("陆无咎", "太玄剑宗内门首席。"),
            card("沈照微", "太玄剑宗大师姐。"),
        ];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("你们两个怎么看？"),
                actor("陆无咎", "剑先摆在明处，别让人看出我们心虚。"),
                actor("沈照微", "我同意，但灯要压住，别照到廊下。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into(), "沈照微".into()],
            "继续说。",
            2,
            false,
        );
        let link = ledger
            .causal
            .iter()
            .find(|beat| beat.kind == "reaction")
            .expect("应记录角色间因果");
        assert_eq!(link.from, "陆无咎");
        assert_eq!(link.to, "沈照微");
        assert!(link.cause.contains("剑先摆"));
        assert!(link.effect.contains("灯要压住"));
        let lu = ledger.render_for_actor_named("xiuxian_lu", "陆无咎", false);
        assert!(lu.contains("陆无咎 → 沈照微"));
    }

    #[test]
    fn private_aside_is_only_visible_to_its_owners() {
        let cards = vec![
            card("陆无咎", "太玄剑宗内门首席。"),
            card("沈照微", "太玄剑宗大师姐。"),
            card("何守拙", "戒律堂巡夜执事。"),
        ];
        let mut aside = actor("陆无咎", "别声张，炉灰里有半枚残丹。");
        aside.extra = serde_json::json!({
            "dimworld_earshot": ["xiuxian_lu", "xiuxian_shen"],
            "dimworld_aside_to": "沈照微",
        });
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![user("你们在说什么？"), aside],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into(), "沈照微".into(), "何守拙".into()],
            "继续说。",
            2,
            false,
        );
        assert!(!ledger.private_facts.is_empty());
        let lu = ledger.render_for_actor_named("xiuxian_lu", "陆无咎", false);
        assert!(lu.contains("炉灰里有半枚残丹"));
        let he = ledger.render_for_actor_named("he_id", "何守拙", false);
        assert!(!he.contains("炉灰里有半枚残丹"));
    }

    #[test]
    fn offscreen_plans_persist_and_render_for_the_actor() {
        let cards = vec![card("赵怀灯", "灯楼录事。")];
        let mut chat = ChatFile {
            header: serde_json::json!({
                "chat_metadata": {
                    "dimworld_director": {
                        "offscreen": [{
                            "name": "赵怀灯",
                            "action": "把桐木匣放到门槛内侧，封条朝上。",
                            "intent": "若拖痕成立就当场登册。",
                            "turn": 3
                        }]
                    }
                }
            }),
            messages: vec![user("灯别灭了。")],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["赵怀灯".into()],
            "继续说。",
            3,
            false,
        );
        let plan = ledger
            .plans
            .iter()
            .find(|plan| plan.name == "赵怀灯")
            .expect("应沉淀计划");
        assert!(plan.current_step.contains("桐木匣"));
        assert!(plan.goal.contains("登册"));
        let text = ledger.render_for_actor_named("zhao_id", "赵怀灯", false);
        assert!(text.contains("你的当前计划"));
        // 写回 header 后仍然能读出来。
        ledger.save(&mut chat);
        assert!(SceneLedger::load(&chat).is_some_and(|saved| !saved.plans.is_empty()));
    }

    #[test]
    fn single_soft_ledger_allows_evasion_but_keeps_consequences() {
        let ledger = SceneLedger {
            premise: "巡夜人已经到门外，炉火和脚印还没处理。".into(),
            facts: vec!["门闩被铁片撬开一道缝。".into()],
            open_questions: vec![OpenQuestion {
                text: "你到底是来抢丹，还是来灭口？".into(),
                asked_turn: 2,
                status: "open".into(),
                answer: String::new(),
            }],
            causal: vec![CausalBeat {
                turn: 3,
                source: "player".into(),
                cause: "玩家让沈照微决定先灭炉还是先走".into(),
                effect: String::new(),
                actors: vec!["沈照微".into()],
                status: "open".into(),
                ..Default::default()
            }],
            plans: vec![ActorPlan {
                name: "沈照微".into(),
                goal: "拿到压住魔脉的药，同时保住大师姐身份".into(),
                current_step: "先把炉火和脚印处理掉".into(),
                blocker: "巡夜人已经到门外".into(),
                status: "active".into(),
                updated_turn: 3,
            }],
            ..Default::default()
        };
        let text = ledger.render_for_single_actor("xiuxian_shen", "沈照微");
        assert!(text.contains("可以回避、撒谎、拖延"));
        assert!(!text.contains("必须有人正面回答"));
        assert!(text.contains("还没落地的因果"));
        assert!(text.contains("你的长期目标"));
        assert!(text.contains("门闩被铁片撬开"));
    }

    #[test]
    fn unanswered_questions_expire_after_three_turns() {
        let mut ledger = SceneLedger {
            premise: "门外有人，屋里还有一炉火。".into(),
            open_questions: vec![OpenQuestion {
                text: "你刚才在找什么？".into(),
                asked_turn: 1,
                status: "open".into(),
                answer: String::new(),
            }],
            last_turn: 3,
            ..Default::default()
        };
        let messages = vec![
            user("你刚才在找什么？"),
            actor("沈照微", "找能用的。"),
            user("炉子里还有火。"),
            actor("沈照微", "火不能留。"),
            user("外面有人在走。"),
            actor("沈照微", "关门。"),
            user("你拿什么换？"),
            actor("沈照微", "腰牌押你手里。"),
        ];
        // 第 5 拍审计第 4 拍：问题从第 1 拍起连续三拍没人正面答，过期。
        ledger.audit_previous_round(&messages, 5);
        assert_eq!(ledger.open_questions[0].status, "dropped");
        assert!(ledger.open_questions[0].answer.contains("过期"));
        let text = ledger.render_for_single_actor("xiuxian_shen", "沈照微");
        assert!(!text.contains("你刚才在找什么？"));
    }

    #[test]
    fn opening_threat_thread_is_kept_and_reminded() {
        let mut zero = card("零", "废土维修师。").1;
        zero.first_mes = "垃圾堆动了一下。\n\n“还有，后面有人要杀你。三个。要我拆吗？”".into();
        let cards = vec![("zero".into(), zero)];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("我把零从垃圾堆里拖出来。"),
                actor("零", "她检查断口，没接那句话。"),
                user("酸雨更大了。"),
                actor("零", "她往盖板下挪了半步。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["零".into()],
            "先找地方躲雨。",
            3,
            false,
        );
        let thread = ledger
            .threads
            .iter()
            .find(|thread| thread.text.contains("杀你"))
            .expect("开场威胁应进入线账本");
        assert_eq!(thread.status, "open");
        assert!(thread.terms.iter().any(|term| term == "三个"));
        assert!(!thread.terms.iter().any(|term| term == "一声"));
        assert!(
            ledger
                .issues
                .iter()
                .any(|issue| issue.contains("三个") || issue.contains("杀你"))
        );
    }

    #[test]
    fn user_taking_item_from_another_holder_is_caught_before_actor_speaks() {
        let mut aerdi = card("阿尔缇", "魔王之女，工地社长。").1;
        aerdi.first_mes = "“教会派来的替身勇者？”她把一张皱巴巴的图纸拍到你胸口。".into();
        let cards = vec![("aerdi".into(), aerdi)];
        let single = Group {
            id: "single:aerdi:test".into(),
            name: "单聊".into(),
            members: vec!["aerdi".into()],
            scene_name: Some("地下迷宫入口".into()),
            scenario: Some("阿尔缇堵在门前，等一张施工图。".into()),
            ..Default::default()
        };
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("我把施工图铺在石头上。"),
                actor(
                    "阿尔缇",
                    "她弯腰把图纸捞起来，甩了甩灰浆，卷成筒往腰带上一别。",
                ),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &single,
            &chat,
            &cards,
            &["阿尔缇".into()],
            "我把图纸卷起来，问莉泽守则里有没有这一条。",
            2,
            false,
        );
        assert!(
            ledger
                .issues
                .iter()
                .any(|issue| issue.contains("图纸") && issue.contains("阿尔缇"))
        );
        assert!(
            ledger
                .issues
                .iter()
                .any(|issue| issue.contains("这一拍先接住"))
        );
    }

    #[test]
    fn can_go_question_accepts_short_answer() {
        let question = OpenQuestion {
            text: "我把兽蛋塞进她怀里，问她还能不能走？".into(),
            asked_turn: 2,
            status: "open".into(),
            answer: String::new(),
        };
        let replies = [actor(
            "岚",
            "我接住蛋，低头嗅了一下。温的，不是烫。\n\n“能走。”",
        )];
        let refs: Vec<&ChatMessage> = replies.iter().collect();
        assert!(answer_in_replies(&question, &refs, &["岚".into()]).is_some());
    }

    #[test]
    fn handoff_target_does_not_pick_a_worker_mentioned_later() {
        assert_eq!(
            handoff_target("我把图纸塞进怀里。剑刃离你后颈不远，我冲工人喊。", &[]),
            None
        );
        assert_eq!(
            handoff_target("我把图纸塞进旁边那个矮个子魔族工人怀里。", &[]),
            Some("魔族工人".into())
        );
        assert_eq!(
            handoff_target("我把图纸往你手边推了半寸，指头才松开。", &[]),
            Some("你".into())
        );
    }

    #[test]
    fn user_taking_item_from_a_nameless_worker_is_caught() {
        let mut aerdi = card("阿尔缇", "魔王公主。").1;
        aerdi.first_mes = "“图纸给你。本公主缺个画图的。”".into();
        let cards = vec![("aerdi".into(), aerdi)];
        let single = Group {
            id: "single:aerdi:test".into(),
            name: "单聊".into(),
            members: vec!["aerdi".into()],
            scene_name: Some("地下迷宫入口".into()),
            scenario: Some("阿尔缇把施工图交给玩家。".into()),
            ..Default::default()
        };
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("我把施工图铺在石头上。"),
                actor("阿尔缇", "我把图纸一拢，塞进旁边那个矮个子魔族工人怀里。"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &single,
            &chat,
            &cards,
            &["阿尔缇".into()],
            "我把图纸卷起来。",
            2,
            false,
        );
        assert_eq!(
            ledger
                .props
                .iter()
                .find(|prop| prop.name == "图纸")
                .map(|prop| prop.owner.as_str()),
            Some("魔族工人")
        );
        assert!(
            ledger
                .issues
                .iter()
                .any(|issue| issue.contains("魔族工人") && issue.contains("角色不能替玩家"))
        );
    }

    #[test]
    fn actor_handoff_clears_the_user_take_conflict() {
        let reply = actor(
            "阿尔缇",
            "我把矿灯往你手里一按，灯绳还绕在我指头上，拽了一下才松。",
        );
        let mut ledger = SceneLedger {
            props: vec![PropFact {
                name: "矿灯".into(),
                owner: "阿尔缇".into(),
                note: String::new(),
            }],
            contradictions: vec![Contradiction {
                text: "「矿灯」账本最后在阿尔缇手里/身上；用户这一句却直接写“我拿矿灯照着斜井口，”。这一拍先接住：写阿尔缇把矿灯交给玩家，或写玩家从阿尔缇手里接过；角色不能替玩家把东西卷走/拿走。".into(),
                turn: 2,
            }],
            ..Default::default()
        };
        ledger.detect_prop_handoff(&[&reply], 2);
        assert!(ledger.contradictions.is_empty());
        assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
    }

    #[test]
    fn actor_calling_the_lamp_by_its_cord_still_hands_it_over() {
        let reply = actor(
            "阿尔缇",
            "我抬手把灯绳从角上摘下来，往你手里一塞。灯晃了两晃，光圈扫过井壁。",
        );
        let mut ledger = SceneLedger {
            props: vec![PropFact {
                name: "矿灯".into(),
                owner: "阿尔缇".into(),
                note: String::new(),
            }],
            contradictions: vec![Contradiction {
                text:
                    "「矿灯」账本最后在阿尔缇手里/身上；用户这一句却直接写“我拿矿灯照着斜井口，”。"
                        .into(),
                turn: 2,
            }],
            ..Default::default()
        };
        ledger.detect_prop_handoff(&[&reply], 2);
        assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
        assert!(ledger.contradictions.is_empty());
    }

    #[test]
    fn last_prop_mention_wins_when_actor_takes_and_returns() {
        let reply = actor(
            "阿尔缇",
            "我从你手里抽过图纸，翻过来看了看背面。看完把图纸折好，直接塞回你手里。",
        );
        let mut ledger = SceneLedger {
            props: vec![PropFact {
                name: "图纸".into(),
                owner: "阿尔缇".into(),
                note: String::new(),
            }],
            contradictions: vec![Contradiction {
                text: "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我在图纸背面画通风路线，”。".into(),
                turn: 23,
            }],
            ..Default::default()
        };
        ledger.detect_prop_handoff(&[&reply], 23);
        assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
        assert!(ledger.contradictions.is_empty());
    }

    #[test]
    fn prop_aliases_are_normalized_to_one_owner() {
        let mut ledger = SceneLedger {
            props: vec![
                PropFact {
                    name: "图纸".into(),
                    owner: "你".into(),
                    note: "开场交到玩家手里".into(),
                },
                PropFact {
                    name: "施工图".into(),
                    owner: "阿尔缇".into(),
                    note: String::new(),
                },
            ],
            ..Default::default()
        };
        ledger.normalize_prop_aliases();
        assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
    }

    #[test]
    fn actor_reinserting_prop_after_user_put_it_away_is_caught() {
        let user_message = user("我把图纸塞进外套里侧。");
        let reply = actor(
            "阿尔缇",
            "我把图纸从碎石底下抽出来，抖掉灰，卷了两圈塞进你外套里侧。",
        );
        let mut ledger = SceneLedger {
            props: vec![PropFact {
                name: "图纸".into(),
                owner: "你".into(),
                note: String::new(),
            }],
            ..Default::default()
        };
        ledger.detect_user_action_duplication(&user_message, &[&reply], 13);
        assert!(
            ledger
                .contradictions
                .iter()
                .any(|item| item.text.contains("重复了玩家已完成的动作"))
        );
    }

    #[test]
    fn unregistered_flashlight_is_caught() {
        let reply = actor("阿尔缇", "手电筒的光贴着模板底缝扫过去。");
        let mut ledger = SceneLedger::default();
        ledger.detect_unregistered_props(&[&reply], 25);
        assert!(
            ledger
                .contradictions
                .iter()
                .any(|item| item.text.contains("手电筒") && item.text.contains("没有来源"))
        );
    }

    #[test]
    fn mood_persists_between_turns_and_decays() {
        let happy = actor("阿尔缇", "我笑出声：“行，本公主给你记一功！”");
        let quiet = actor("阿尔缇", "我把手按在料槽边，没说话。");
        let mut ledger = SceneLedger::default();
        ledger.update_mood(&[&happy], 3);
        assert_eq!(ledger.mood.label, "laugh");
        assert!(ledger.mood.intensity > 0);
        ledger.update_mood(&[&quiet], 4);
        assert_eq!(ledger.mood.label, "laugh");
        for turn in [6, 8, 10, 12, 14] {
            ledger.update_mood(&[&quiet], turn);
        }
        assert_eq!(ledger.mood.intensity, 0);
        assert!(ledger.mood.label.is_empty());
    }

    #[test]
    fn three_actor_first_person_openings_are_flagged() {
        let mut ledger = SceneLedger::default();
        for turn in 1..=3 {
            let reply = actor("阿尔缇", "我蹲下去，拿矿灯照了照石壁。");
            ledger.record_openings(&[&reply], turn);
        }
        assert!(ledger.monotone_openings());
    }

    #[test]
    fn mechanical_axis_jam_is_not_a_stage_invention() {
        let ledger = SceneLedger {
            premise: "【地下迷宫入口】阿尔缇堵在门前，带着一群魔族工人，等主角画第一张施工图；莉泽的骑士团正在赶来。".into(),
            ..Default::default()
        };
        let terms = ledger.invented_stage_terms(
            "我一把攥住你的手腕，翻过来看那道口子。从外套内袋扯出条布带。笨手。轴卡死了就卸轮，别硬掰。",
        );
        assert!(terms.is_empty(), "不应把机械故障当成新地点/大事: {terms:?}");
    }

    #[test]
    fn actor_placing_prop_in_front_of_user_clears_the_conflict() {
        let reply = actor(
            "阿尔缇",
            "我把图纸从内袋抽出来，抖开，铺在你手边的石面上，压住一角。",
        );
        let mut ledger = SceneLedger {
            props: vec![PropFact {
                name: "图纸".into(),
                owner: "阿尔缇".into(),
                note: String::new(),
            }],
            contradictions: vec![Contradiction {
                text: "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我在图纸背面画通风路线，”。".into(),
                turn: 23,
            }],
            ..Default::default()
        };
        ledger.detect_prop_handoff(&[&reply], 23);
        assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
        assert!(ledger.contradictions.is_empty());
    }

    #[test]
    fn rusted_axle_is_not_a_stage_invention() {
        let ledger = SceneLedger::default();
        for text in [
            "堵得住。轴锈死了，得垫碎石推。",
            "那车轴都锈死了，推过去得喊四个人。",
            "推之前说一声会死。",
            "轴卡死了就卸轮，别硬掰。",
            "跑了一天，累死了。",
        ] {
            let terms = ledger.invented_stage_terms(text);
            assert!(terms.is_empty(), "{text} 不应被当成新地点/大事: {terms:?}");
        }
    }

    #[test]
    fn real_death_still_counts_as_an_irreversible_event() {
        let ledger = SceneLedger::default();
        let terms = ledger.invented_stage_terms("矿洞塌了，底下埋着的人全死了。");
        assert!(
            terms
                .iter()
                .any(|term| term == "死了" || term.contains('人')),
            "{terms:?}"
        );
    }

    #[test]
    fn mine_tunnel_is_not_a_stage_invention() {
        let ledger = SceneLedger::default();
        let terms = ledger.invented_stage_terms("魔王城不排污水，矿洞里全是味儿。");
        assert!(terms.is_empty(), "{terms:?}");
    }

    #[test]
    fn blocking_the_cave_mouth_is_not_a_stage_invention() {
        let ledger = SceneLedger {
            premise: "【地下迷宫入口】阿尔缇堵在门前，等主角画第一张施工图。".into(),
            ..Default::default()
        };
        let terms = ledger.invented_stage_terms("我往斜井口前挪了半步，正好挡住洞口那截。");
        assert!(terms.is_empty(), "动作+洞口不应被当成新地点: {terms:?}");
    }

    #[test]
    fn two_of_three_actor_first_person_openings_are_flagged() {
        let mut ledger = SceneLedger::default();
        for (turn, text) in [
            (1, "我蹲下去，拿矿灯照了照石壁。"),
            (2, "我把手按在木撑上，试了试裂纹。"),
            (3, "靴底碾过碎石，声音发闷。"),
        ] {
            let reply = actor("阿尔缇", text);
            ledger.record_openings(&[&reply], turn);
        }
        assert!(ledger.monotone_openings());
    }

    #[test]
    fn repeated_actor_openings_are_flagged() {
        let mut ledger = SceneLedger::default();
        for turn in [1, 2] {
            let reply = actor("阿尔缇", "我贴着门板没动，耳朵往门缝那边偏了偏。");
            ledger.record_openings(&[&reply], turn);
        }
        assert!(ledger.repeated_openings());
    }

    #[test]
    fn actor_saying_player_drawn_the_spacing_is_a_pov_drift() {
        let reply = actor("阿尔缇", "老灰，按他画的间距摆，一根不许省。");
        let mut ledger = SceneLedger {
            pov: "first".into(),
            present: vec!["阿尔缇".into()],
            roles: vec![RoleFact {
                name: "阿尔缇".into(),
                role: "魔王之女".into(),
            }],
            ..Default::default()
        };
        ledger.detect_pov_drift(&[&reply], 3);
        assert!(!ledger.contradictions.is_empty());
    }

    #[test]
    fn plural_them_is_not_player_as_third_person() {
        let reply = actor(
            "阿尔缇",
            "先让他们喊，喊累了自然探头慢。你扶稳梯脚，别乱动。",
        );
        let mut ledger = SceneLedger {
            pov: "first".into(),
            present: vec!["阿尔缇".into()],
            roles: vec![RoleFact {
                name: "阿尔缇".into(),
                role: "魔王之女".into(),
            }],
            ..Default::default()
        };
        ledger.detect_pov_drift(&[&reply], 7);
        assert!(ledger.contradictions.is_empty());
    }

    #[test]
    fn plural_them_in_give_and_wait_phrases_is_not_pov_drift() {
        for text in [
            "矿灯被你从我角上摘走了，灯绳还晃着。清砂是装给他们看的。",
            "堵得住。但不是现在——等他们下到中段，声音盖过去再动。",
        ] {
            let reply = actor("阿尔缇", text);
            let mut ledger = SceneLedger {
                pov: "first".into(),
                present: vec!["阿尔缇".into()],
                roles: vec![RoleFact {
                    name: "阿尔缇".into(),
                    role: "魔王之女".into(),
                }],
                ..Default::default()
            };
            ledger.detect_pov_drift(&[&reply], 5);
            assert!(ledger.contradictions.is_empty(), "{text}");
        }
    }

    #[test]
    fn actor_pressing_the_blueprint_against_the_player_coat_clears_it() {
        let reply = actor(
            "阿尔缇",
            "手隔着布按到你外套外侧，摸到纸角，往里一推，推到肋下。",
        );
        let mut ledger = SceneLedger {
            props: vec![PropFact {
                name: "图纸".into(),
                owner: "阿尔缇".into(),
                note: String::new(),
            }],
            contradictions: vec![Contradiction {
                text: "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我把图纸塞进外套里侧。”。".into(),
                turn: 13,
            }],
            ..Default::default()
        };
        ledger.resolve_implicit_take(&[&reply], 13);
        assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
        assert!(ledger.contradictions.is_empty());
    }

    #[test]
    fn actor_laying_the_blueprint_on_the_rubble_clears_the_conflict() {
        let reply = actor(
            "阿尔缇",
            "图纸从我外套里侧抽出来，甩开，背面朝上拍在碎石上。炭笔跟着递过去。",
        );
        let mut ledger = SceneLedger {
            props: vec![PropFact {
                name: "图纸".into(),
                owner: "阿尔缇".into(),
                note: String::new(),
            }],
            contradictions: vec![Contradiction {
                text: "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我在图纸背面画通风路线，”。".into(),
                turn: 23,
            }],
            ..Default::default()
        };
        ledger.detect_prop_handoff(&[&reply], 23);
        assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
        assert!(ledger.contradictions.is_empty());
    }

    #[test]
    fn waiting_for_a_named_reviewer_is_not_player_pov() {
        let reply = actor(
            "阿尔缇",
            "“审查官午后到，料槽这半截还没浇完。”我把纸往你面前一推，“你现在是让本公主停机等他，还是抢在凝之前浇完？”",
        );
        let mut ledger = SceneLedger {
            pov: "first".into(),
            present: vec!["阿尔缇".into()],
            roles: vec![RoleFact {
                name: "阿尔缇".into(),
                role: "魔王之女".into(),
            }],
            ..Default::default()
        };
        ledger.detect_pov_drift(&[&reply], 30);
        assert!(ledger.contradictions.is_empty());
    }

    #[test]
    fn actor_accepting_the_user_took_the_lamp_clears_it() {
        let reply = actor(
            "阿尔缇",
            "矿灯被你从我角上摘走了，灯绳还晃着。我愣了一下，把手缩回来。",
        );
        let mut ledger = SceneLedger {
            props: vec![PropFact {
                name: "矿灯".into(),
                owner: "阿尔缇".into(),
                note: String::new(),
            }],
            contradictions: vec![Contradiction {
                text:
                    "「矿灯」账本最后在阿尔缇手里/身上；用户这一句却直接写“我拿矿灯照着斜井口，”。"
                        .into(),
                turn: 2,
            }],
            ..Default::default()
        };
        ledger.detect_prop_handoff(&[&reply], 2);
        assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
        assert!(ledger.contradictions.is_empty());
    }

    #[test]
    fn actor_handing_the_blueprint_back_clears_the_conflict() {
        let reply = actor("阿尔缇", "我把图纸折好，直接塞回你手里，没多留一秒。");
        let mut ledger = SceneLedger {
            props: vec![PropFact {
                name: "图纸".into(),
                owner: "阿尔缇".into(),
                note: String::new(),
            }],
            contradictions: vec![Contradiction {
                text: "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我在图纸背面画通风路线，”。".into(),
                turn: 23,
            }],
            ..Default::default()
        };
        ledger.detect_prop_handoff(&[&reply], 23);
        assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
        assert!(ledger.contradictions.is_empty());
    }

    #[test]
    fn actor_acknowledging_an_implicit_take_clears_the_conflict() {
        let reply = actor("阿尔缇", "我外套内衬空了一块，手在边上按了按，没按到纸。");
        let mut ledger = SceneLedger {
            props: vec![
                PropFact {
                    name: "图纸".into(),
                    owner: "阿尔缇".into(),
                    note: String::new(),
                },
                PropFact {
                    name: "施工图".into(),
                    owner: "阿尔缇".into(),
                    note: String::new(),
                },
            ],
            contradictions: vec![Contradiction {
                text: "「图纸」账本最后在阿尔缇手里/身上；用户这一句却直接写“我把图纸卷起来，”。这一拍先接住：写阿尔缇把图纸交给玩家，或写玩家从阿尔缇手里接过；角色不能替玩家把东西卷走/拿走。".into(),
                turn: 5,
            }],
            ..Default::default()
        };
        ledger.resolve_implicit_take(&[&reply], 5);
        assert!(ledger.contradictions.is_empty());
        assert!(ledger.props.iter().all(|prop| prop.owner == "你"));
    }

    #[test]
    fn third_party_pronoun_with_named_worker_is_not_pov() {
        let reply = actor(
            "阿尔缇",
            "工头应声往上跑。我伸手把他拦在台阶半腰：“你上去，别站井口，从侧坡绕。”",
        );
        let mut ledger = SceneLedger {
            pov: "first".into(),
            present: vec!["阿尔缇".into()],
            ..Default::default()
        };
        ledger.detect_pov_drift(&[&reply], 3);
        assert!(
            ledger
                .contradictions
                .iter()
                .all(|item| !item.text.contains("视角摇摆"))
        );
    }

    #[test]
    fn named_female_third_with_a_pronoun_is_not_player_pov() {
        let reply = actor(
            "阿尔缇",
            "莉泽蹲下去，她手套按在车板边上。我往前半步，挡住她起身的视线。",
        );
        let mut ledger = SceneLedger {
            pov: "first".into(),
            present: vec!["阿尔缇".into()],
            roles: vec![RoleFact {
                name: "阿尔缇".into(),
                role: "魔王之女".into(),
            }],
            ..Default::default()
        };
        ledger.detect_pov_drift(&[&reply], 12);
        assert!(ledger.contradictions.is_empty());
    }

    #[test]
    fn actor_calling_the_players_coat_him_is_still_pov_drift() {
        let reply = actor("阿尔缇", "我伸手把他外套前襟拢好，遮住图纸鼓出来的那块。");
        let mut ledger = SceneLedger {
            pov: "first".into(),
            present: vec!["阿尔缇".into()],
            roles: vec![RoleFact {
                name: "阿尔缇".into(),
                role: "魔王之女".into(),
            }],
            ..Default::default()
        };
        ledger.detect_pov_drift(&[&reply], 14);
        assert!(!ledger.contradictions.is_empty());
    }

    #[test]
    fn knight_term_matches_named_third_party_and_soft_answer() {
        assert!(term_seen("骑士团", "莉泽带人走了，门口留下两个骑士。"));
        assert!(soft_term_match("堵住", "堵。堵直道。"));
    }

    #[test]
    fn single_third_person_without_i_is_flagged() {
        let mut zero = card("零", "废土维修师。").1;
        zero.first_mes = "“别看了。”".into();
        let cards = vec![("zero".into(), zero)];
        let single = Group {
            id: "single:zero:test".into(),
            name: "单聊".into(),
            members: vec!["zero".into()],
            scenario: Some("废土夜雨。".into()),
            ..Default::default()
        };
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("我把零拖出来。"),
                actor("零", "零把电源翻过来，拇指刮掉一层绿锈。"),
            ],
            timing_len_hint: None,
        };
        let ledger =
            SceneLedger::prepare(&single, &chat, &cards, &["零".into()], "先躲雨。", 2, false);
        assert!(
            ledger
                .issues
                .iter()
                .any(|issue| issue.contains("单聊视角") && issue.contains("没有“我”"))
        );
    }

    #[test]
    fn single_pov_drift_is_flagged_when_actor_calls_player_he() {
        let mut lan = card("岚", "黑潮教巫女。").1;
        lan.first_mes = "“别碰那只蛋。”她挡在石槽前。".into();
        let cards = vec![("lan".into(), lan)];
        let single = Group {
            id: "single:lan:test".into(),
            name: "单聊".into(),
            members: vec!["lan".into()],
            scene_name: Some("星坠湖祭坛".into()),
            scenario: Some("黑潮教在献祭，岚护着兽蛋。".into()),
            ..Default::default()
        };
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("我伸手去抹石槽边的灰。"),
                actor("岚", "我从石柱后探出半张脸，看他拿手去抹。"),
            ],
            timing_len_hint: None,
        };
        let ledger =
            SceneLedger::prepare(&single, &chat, &cards, &["岚".into()], "别动。", 2, false);
        assert!(
            ledger
                .issues
                .iter()
                .any(|issue| issue.contains("单聊视角") && issue.contains("第三人称"))
        );
        assert!(
            ledger
                .render_for_single_actor("lan", "岚")
                .contains("全部用“我”")
        );
    }

    #[test]
    fn opening_thread_is_marked_seen_when_actor_mentions_it() {
        let mut zero = card("零", "废土维修师。").1;
        zero.first_mes = "“还有，后面有人要杀你。三个。要我拆吗？”".into();
        let cards = vec![("zero".into(), zero)];
        let chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![
                user("我把零从垃圾堆里拖出来。"),
                actor("零", "她检查断口，没接那句话。"),
                user("酸雨更大了。"),
                actor("零", "“那三个，是拆，还是跑？”"),
            ],
            timing_len_hint: None,
        };
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["零".into()],
            "先躲雨。",
            3,
            false,
        );
        let thread = ledger
            .threads
            .iter()
            .find(|thread| thread.text.contains("杀你"))
            .expect("开场威胁应进入线账本");
        assert_eq!(thread.last_seen, 2);
        assert_eq!(thread.status, "open");
    }

    #[test]
    fn scene_state_time_is_kept_in_sync() {
        let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
        let mut chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![user("天亮了。")],
            timing_len_hint: None,
        };
        chat.set_scene_state(&SceneState {
            time_of_day: "夜里".into(),
            location: "山门".into(),
            ..Default::default()
        });
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into()],
            "天亮了。",
            1,
            false,
        );
        ledger.save(&mut chat);
        assert_eq!(ledger.time, "天亮");
        assert!(SceneLedger::load(&chat).is_some());
    }

    #[test]
    fn user_scene_edit_is_not_overwritten_by_stale_ledger() {
        let cards = vec![card("陆无咎", "太玄剑宗内门首席。")];
        let mut chat = ChatFile {
            header: serde_json::json!({ "chat_metadata": {} }),
            messages: vec![user("我们进了旧巷道。")],
            timing_len_hint: None,
        };
        // 账本停在旧地点，用户在场景面板里把地点改成旧巷道。
        let mut stale = SceneLedger::default();
        stale.location = "未标注".into();
        stale.save(&mut chat);
        chat.set_scene_state(&SceneState {
            time_of_day: "夜里".into(),
            location: "旧巷道·塌方段".into(),
            ..Default::default()
        });
        let ledger = SceneLedger::prepare(
            &group(),
            &chat,
            &cards,
            &["陆无咎".into()],
            "继续往前。",
            1,
            false,
        );
        assert_eq!(ledger.location, "旧巷道·塌方段");
        ledger.apply_to_chat(&mut chat);
        assert_eq!(
            chat.scene_state().unwrap().location,
            "旧巷道·塌方段",
            "账本不能把手动场景改回去"
        );
    }
}
