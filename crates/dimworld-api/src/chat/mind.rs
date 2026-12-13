//! 角色心智卡：把散在账本里的欲望、恐惧、秘密、对人态度和情绪
//! 合成一张只给这个角色自己看的小卡。它不生成新的事实，只做确定性
//! 归纳，避免每轮多跑一次模型，也避免角色把自己的秘密当公开信息说出去。

use serde::{Deserialize, Serialize};

use super::beat::BeatContract;
use super::continuity::SceneLedger;
use super::*;

const MIND_KEY: &str = "dimworld_mind";
const MAX_HISTORY_ACTORS: usize = 24;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct MindCard {
    pub turn: usize,
    pub desire: String,
    pub fear: String,
    pub secret: String,
    pub stance: String,
    pub mood: String,
    pub unresolved: String,
    pub knowledge_gap: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct MindBook {
    pub actors: std::collections::BTreeMap<String, MindCard>,
}

impl MindBook {
    fn load(chat: &ChatFile) -> Option<Self> {
        chat.header
            .pointer(&format!("/chat_metadata/{MIND_KEY}"))
            .and_then(|value| serde_json::from_value(value.clone()).ok())
    }

    fn save(&self, chat: &mut ChatFile) {
        if !chat.header.is_object() {
            chat.header = serde_json::json!({});
        }
        let Some(header) = chat.header.as_object_mut() else {
            return;
        };
        let metadata = header
            .entry("chat_metadata")
            .or_insert_with(|| serde_json::json!({}));
        if !metadata.is_object() {
            *metadata = serde_json::json!({});
        }
        if let Some(slot) = metadata.as_object_mut() {
            slot.insert(MIND_KEY.to_string(), serde_json::json!(self));
        }
    }
}

/// 生成前给演员看的心智卡。只用已经落盘的账本和上一拍，不预支
/// 这一拍还没发生的变化；这一拍的新牌由 `BeatContract` 单独注入。
pub(crate) fn actor_note(
    chat: &ChatFile,
    actor_id: &str,
    actor_name: &str,
    contract: Option<&BeatContract>,
    goal: Option<&str>,
) -> Option<String> {
    let card = compose(chat, actor_id, actor_name, contract, goal);
    if card.is_empty() {
        None
    } else {
        Some(card.render())
    }
}

/// 正文落盘后把这一拍归纳进心智卡。没有新信息时保留上一张卡的
/// 欲望/恐惧/秘密，避免角色每轮像失忆一样换一套动机。
pub(crate) fn record(
    chat: &mut ChatFile,
    actor_id: &str,
    actor_name: &str,
    contract: Option<&BeatContract>,
    goal: Option<&str>,
) {
    let card = compose(chat, actor_id, actor_name, contract, goal);
    if card.is_empty() {
        return;
    }
    let mut book = MindBook::load(chat).unwrap_or_default();
    book.actors.insert(actor_id.to_string(), card);
    // 群聊角色多时只保留最近活跃的，header 不能无限长。
    if book.actors.len() > MAX_HISTORY_ACTORS {
        let ids = book.actors.keys().cloned().collect::<Vec<_>>();
        let excess = book.actors.len() - MAX_HISTORY_ACTORS;
        for id in ids.into_iter().take(excess) {
            book.actors.remove(&id);
        }
    }
    book.save(chat);
}

fn compose(
    chat: &ChatFile,
    actor_id: &str,
    actor_name: &str,
    contract: Option<&BeatContract>,
    goal: Option<&str>,
) -> MindCard {
    let ledger = SceneLedger::load(chat).unwrap_or_default();
    let previous = MindBook::load(chat)
        .and_then(|book| book.actors.get(actor_id).cloned())
        .unwrap_or_default();
    let turn = super::director::current_turn(chat) as usize;
    let contract = contract.filter(|contract| contract.is_useable());
    let plan = ledger
        .plans
        .iter()
        .find(|plan| plan.name == actor_name || plan.name == actor_id);

    let desire = first_nonempty([
        contract.map(|card| card.want.as_str()).unwrap_or(""),
        goal.unwrap_or(""),
        plan.map(|plan| plan.goal.as_str()).unwrap_or(""),
        previous.desire.as_str(),
    ]);
    let fear = first_nonempty([
        contract.map(|card| card.obstacle.as_str()).unwrap_or(""),
        plan.map(|plan| plan.blocker.as_str()).unwrap_or(""),
        contract.map(|card| card.exit_pressure.as_str()).unwrap_or(""),
        previous.fear.as_str(),
    ]);
    let secret = ledger
        .private_facts
        .iter()
        .rev()
        .find(|fact| {
            fact.owners
                .iter()
                .any(|owner| owner == actor_id || owner == actor_name)
        })
        .map(|fact| clip(&fact.text, 60))
        .filter(|text| !text.trim().is_empty())
        .or_else(|| {
            contract
                .map(|card| clip(&card.subtext, 60))
                .filter(|text| !text.trim().is_empty())
        })
        .unwrap_or_else(|| previous.secret.clone());
    let belief = chat
        .beliefs_for(actor_id)
        .into_iter()
        .max_by_key(|belief| belief.trust.abs());
    let stance = belief
        .map(|belief| {
            let attitude = belief.attitude.trim();
            if attitude.is_empty() {
                format!("{}（信任 {}）", belief.target_id, belief.trust)
            } else {
                format!("{}：{}（信任 {}）", belief.target_id, attitude, belief.trust)
            }
        })
        .unwrap_or_else(|| previous.stance.clone());
    let mood = chat
        .messages
        .iter()
        .rev()
        .find(|message| {
            message.speaker_id() == Some(actor_id)
                && !message.is_user
                && !message.is_system
                && !message.active_text().trim().is_empty()
        })
        .and_then(|message| message.emotion())
        .map(|emotion| dimworld_domain::expression_label(emotion).to_string())
        .filter(|label| !label.trim().is_empty())
        .or_else(|| {
            let label = ledger.mood.label.trim();
            (!label.is_empty()).then(|| label.to_string())
        })
        .unwrap_or_else(|| previous.mood.clone());
    let unresolved = first_nonempty([
        ledger
            .open_questions
            .iter()
            .rev()
            .find(|question| question.status == "open")
            .map(|question| question.text.as_str())
            .unwrap_or(""),
        plan.map(|plan| plan.blocker.as_str()).unwrap_or(""),
        plan.map(|plan| plan.current_step.as_str()).unwrap_or(""),
        previous.unresolved.as_str(),
    ]);
    let knowledge_gap = contract
        .map(|card| clip(&card.knowledge_gap, 60))
        .unwrap_or_else(|| previous.knowledge_gap.clone());

    MindCard {
        turn,
        desire: clip(&desire, 60),
        fear: clip(&fear, 60),
        secret: clip(&secret, 70),
        stance: clip(&stance, 70),
        mood: clip(&mood, 24),
        unresolved: clip(&unresolved, 60),
        knowledge_gap,
    }
}

impl MindCard {
    fn is_empty(&self) -> bool {
        self.desire.is_empty()
            && self.fear.is_empty()
            && self.secret.is_empty()
            && self.stance.is_empty()
            && self.mood.is_empty()
            && self.unresolved.is_empty()
            && self.knowledge_gap.is_empty()
    }

    fn render(&self) -> String {
        let mut lines = vec!["【你此刻的心里｜只作行为底色，不要直接说出来】".to_string()];
        let mut push = |label: &str, value: &str, hint: &str| {
            if !value.trim().is_empty() {
                if hint.is_empty() {
                    lines.push(format!("- {label}：{}", value.trim()));
                } else {
                    lines.push(format!("- {label}：{}（{}）", value.trim(), hint));
                }
            }
        };
        push("想要", &self.desire, "");
        push("怕", &self.fear, "别用台词解释，用动作或停顿");
        push("不能让人知道", &self.secret, "守住它，不要主动公开");
        push("对那个人", &self.stance, "态度会从称呼、距离和让步里露出来");
        push("情绪", &self.mood, "不要报情绪名");
        push("还欠着", &self.unresolved, "");
        push("你以为", &self.knowledge_gap, "可能有误，不要当众说成事实");
        lines.join("\n")
    }
}

fn first_nonempty<'a>(values: impl IntoIterator<Item = &'a str>) -> String {
    values
        .into_iter()
        .map(str::trim)
        .find(|value| !value.is_empty())
        .unwrap_or("")
        .to_string()
}

fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimworld_domain::{ActorBelief, ChatMessage};

    fn chat_with_ledger() -> ChatFile {
        let mut chat = ChatFile::default();
        chat.header = serde_json::json!({
            "chat_metadata": {
                "dimworld_scene_ledger": {
                    "private_facts": [{
                        "text": "炉灰里有半枚残丹。",
                        "owners": ["shen"],
                        "turn": 3
                    }],
                    "plans": [{
                        "name": "沈照微",
                        "goal": "压住魔脉",
                        "current_step": "先确认炉灰里是不是残丹",
                        "blocker": "戒律堂的人在门外",
                        "status": "active"
                    }],
                    "open_questions": [{
                        "text": "她要不要承认炉灰里的残丹？",
                        "asked_turn": 3,
                        "status": "open",
                        "answer": ""
                    }]
                }
            }
        });
        chat.messages.push(ChatMessage::assistant("沈照微", "别出声。"));
        chat.set_actor_beliefs(&[ActorBelief {
            actor_id: "shen".into(),
            target_id: "lu".into(),
            attitude: "戒备".into(),
            trust: -30,
            knows: vec![],
            notes: String::new(),
        }]);
        chat
    }

    #[test]
    fn mind_card_reads_desire_fear_secret_and_stance() {
        let chat = chat_with_ledger();
        let contract = BeatContract {
            want: "把残丹藏进袖里".into(),
            obstacle: "陆无咎盯着她的手".into(),
            tactic: "假装整理袖口".into(),
            change: "残丹从炉灰到了她袖中".into(),
            knowledge_gap: "她以为没人看见炉灰".into(),
            ..BeatContract::default()
        };
        let note = actor_note(&chat, "shen", "沈照微", Some(&contract), None).expect("应有心智卡");
        assert!(note.contains("把残丹藏进袖里"));
        assert!(note.contains("陆无咎盯着她的手"));
        assert!(note.contains("炉灰里有半枚残丹"));
        assert!(note.contains("戒备"));
        assert!(note.contains("她要不要承认炉灰里的残丹"));
    }

    #[test]
    fn mind_card_records_from_goal_even_without_beat_contract() {
        let mut chat = ChatFile::default();
        record(&mut chat, "lu", "陆无咎", None, Some("守住山门，不让人半夜下山"));
        let book = MindBook::load(&chat).expect("没有 BeatContract 也应落一张卡");
        assert_eq!(book.actors["lu"].desire, "守住山门，不让人半夜下山");
    }

    #[test]
    fn mind_card_keeps_previous_secret_when_no_new_private_fact() {
        let mut chat = chat_with_ledger();
        record(&mut chat, "shen", "沈照微", None, None);
        let before = MindBook::load(&chat).expect("心智卡应落盘");
        assert_eq!(before.actors["shen"].secret, "炉灰里有半枚残丹。");
        // 私密事实被账本清掉后，上一张卡的秘密仍然保留。
        chat.header["chat_metadata"]["dimworld_scene_ledger"]["private_facts"] = serde_json::json!([]);
        let after = compose(&chat, "shen", "沈照微", None, None);
        assert_eq!(after.secret, "炉灰里有半枚残丹。");
    }
}
