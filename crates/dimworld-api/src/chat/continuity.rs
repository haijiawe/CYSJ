//! 剧情锚点账本：把这一场不能丢的事实、未结问题、道具归属、地点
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
    fn sync_scene_from_chat(&mut self, chat: &ChatFile) {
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
        if !self.location.trim().is_empty() {
            lines.push(format!("地点：{}", clip(&self.location, 120)));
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
            "规则：只在这个账本范围内接；不改地点、在场、道具归属；不替别人拿或递东西；职责内的事按身份处理；不知道就说不知道。"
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
        if !self.location.trim().is_empty() {
            lines.push(format!("地点：{}", clip(&self.location, 120)));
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
                "【场景账本｜只写这些事实的可见变化，不得改道具归属、地点】\n{}",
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
#[path = "continuity/answers.rs"]
mod answers;
#[path = "continuity/extract.rs"]
mod extract;
#[path = "continuity/terms.rs"]
mod terms;
#[cfg(test)]
#[path = "continuity/tests.rs"]
mod tests;
#[path = "continuity/threads.rs"]
mod threads;

use answers::*;
use extract::*;
use terms::*;
use threads::*;
