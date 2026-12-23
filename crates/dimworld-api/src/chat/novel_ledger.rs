//! 互动小说的硬账本：道具归属、已发生事实、未兑现承诺和角色没出口的念头。
//!
//! 小说模式最容易坏的不是文笔，而是连续性：玩家已经把令牌收进袖子，下一轮
//! 角色又写“令牌还在你脚边”；上一轮答应给三成丹，下一轮就忘了。提示词只能
//! 提醒，不能保证，所以这里把每轮可核验的状态写进聊天 header，下一轮以
//! “前情硬账”注入角色上下文。
//!
//! 账本更新走一次轻量模型抽取，在回复落盘后后台执行；抽取失败不影响正文。

use std::sync::Arc;
use std::time::Duration;

use dimworld_domain::ChatFile;
use dimworld_llm::{ChatRequest, InMessage};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ApiState;
use crate::aux_stream::collect_stream;

const LEDGER_KEY: &str = "dimworld_novel_ledger";
const MAX_PROPS: usize = 12;
const MAX_FACTS: usize = 10;
const MAX_PROMISES: usize = 8;
const MAX_PRIVATE: usize = 4;
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct NovelLedger {
    pub props: Vec<PropTrack>,
    pub facts: Vec<String>,
    pub promises: Vec<PromiseTrack>,
    /// 当前角色没有说出口、但作者/读者已经知道的念头；只给本人续写用。
    pub private_notes: Vec<String>,
    pub last_turn: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct PropTrack {
    pub name: String,
    pub owner: String,
    pub location: String,
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct PromiseTrack {
    pub text: String,
    pub from: String,
    pub to: String,
    /// open / done / broken
    pub status: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct LedgerDelta {
    props: Vec<PropTrack>,
    facts: Vec<String>,
    promises: Vec<PromiseTrack>,
    private_notes: Vec<String>,
}

impl NovelLedger {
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

    fn is_empty(&self) -> bool {
        self.props.is_empty()
            && self.facts.is_empty()
            && self.promises.is_empty()
            && self.private_notes.is_empty()
    }

    /// 合并一轮抽取结果。只覆盖明确提到的字段，模型漏填不会清空旧账。
    fn merge(&mut self, delta: LedgerDelta, turn: usize) {
        for incoming in delta.props {
            let name = clip(&incoming.name, 40);
            if name.is_empty() {
                continue;
            }
            let key = canonical_key(&name);
            if let Some(existing) = self
                .props
                .iter_mut()
                .find(|prop| canonical_key(&prop.name) == key)
            {
                if !incoming.owner.trim().is_empty() {
                    existing.owner = clip(&incoming.owner, 40);
                }
                if !incoming.location.trim().is_empty() {
                    existing.location = clip(&incoming.location, 80);
                }
                if !incoming.note.trim().is_empty() {
                    existing.note = clip(&incoming.note, 120);
                }
            } else {
                self.props.push(PropTrack {
                    name,
                    owner: clip(&incoming.owner, 40),
                    location: clip(&incoming.location, 80),
                    note: clip(&incoming.note, 120),
                });
            }
        }
        self.props.truncate(MAX_PROPS);

        for fact in delta.facts {
            let fact = clip(&fact, 160);
            let key = canonical_key(&fact);
            if !fact.is_empty()
                && !self
                    .facts
                    .iter()
                    .any(|existing| canonical_key(existing) == key)
            {
                self.facts.push(fact);
            }
        }
        if self.facts.len() > MAX_FACTS {
            self.facts.drain(0..self.facts.len() - MAX_FACTS);
        }

        for incoming in delta.promises {
            let text = clip(&incoming.text, 120);
            if text.is_empty() {
                continue;
            }
            let status = match incoming.status.trim() {
                "done" | "broken" => incoming.status.trim().to_string(),
                _ => "open".into(),
            };
            if let Some(existing) = self
                .promises
                .iter_mut()
                .find(|promise| promise.text == text)
            {
                existing.status = status;
                if !incoming.from.trim().is_empty() {
                    existing.from = clip(&incoming.from, 40);
                }
                if !incoming.to.trim().is_empty() {
                    existing.to = clip(&incoming.to, 40);
                }
            } else {
                self.promises.push(PromiseTrack {
                    text,
                    from: clip(&incoming.from, 40),
                    to: clip(&incoming.to, 40),
                    status,
                });
            }
        }
        if self.promises.len() > MAX_PROMISES {
            self.promises.drain(0..self.promises.len() - MAX_PROMISES);
        }

        for note in delta.private_notes {
            let note = clip(&note, 160);
            if !note.is_empty() && !self.private_notes.iter().any(|existing| existing == &note) {
                self.private_notes.push(note);
            }
        }
        if self.private_notes.len() > MAX_PRIVATE {
            self.private_notes
                .drain(0..self.private_notes.len() - MAX_PRIVATE);
        }
        self.last_turn = turn;
    }

    /// 给当前角色读的硬上下文。只写“不能改口”的部分，不写写作指导。
    pub(crate) fn render_for_actor(&self, actor_name: &str) -> String {
        let mut lines = Vec::new();
        for prop in &self.props {
            let owner = if prop.owner.trim().is_empty() {
                "归属未定"
            } else {
                prop.owner.trim()
            };
            let location = if prop.location.trim().is_empty() {
                String::new()
            } else {
                format!("，位置：{}", prop.location.trim())
            };
            let note = if prop.note.trim().is_empty() {
                String::new()
            } else {
                format!("（{}）", prop.note.trim())
            };
            lines.push(format!(
                "- {}：在 {} 手里{}{}",
                prop.name, owner, location, note
            ));
        }
        for fact in self.facts.iter().rev().take(5).rev() {
            lines.push(format!("- 已发生：{fact}"));
        }
        for promise in self
            .promises
            .iter()
            .filter(|promise| promise.status == "open")
        {
            if promise.from.is_empty() && promise.to.is_empty() {
                lines.push(format!("- 未兑现：{}", promise.text));
            } else {
                lines.push(format!(
                    "- 未兑现：{} 答应 {}：{}",
                    or_unknown(&promise.from),
                    or_unknown(&promise.to),
                    promise.text
                ));
            }
        }
        for note in &self.private_notes {
            lines.push(format!("- 你没说出口的念头：{note}"));
        }
        if lines.is_empty() {
            return String::new();
        }
        format!(
            "【前情硬账·{actor_name}】\n{}\n以上是已经发生、不能改口的事实。道具位置、承诺和已发生事件以这里为准；玩家角色并不自动知道你的内心。不要逐条复述这份账本。\n如果玩家本轮明确拿走、放下或移动了某件东西，以玩家本轮动作为准，并在正文里体现归属变化。",
            lines.join("\n")
        )
    }
}

fn or_unknown(value: &str) -> &str {
    if value.trim().is_empty() {
        "某人"
    } else {
        value.trim()
    }
}

fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect::<String>() + "…"
}

/// 账本去重键：忽略引号、书名号、标点和空白，避免“令牌”和““征用”令牌”被记成两件东西。
fn canonical_key(text: &str) -> String {
    text.chars()
        .filter(|ch| {
            !ch.is_whitespace()
                && !matches!(
                    ch,
                    '“' | '”'
                        | '"'
                        | '‘'
                        | '’'
                        | '\''
                        | '「'
                        | '」'
                        | '『'
                        | '』'
                        | '《'
                        | '》'
                        | '（'
                        | '）'
                        | '('
                        | ')'
                        | '【'
                        | '】'
                        | '，'
                        | '。'
                        | '、'
                        | '；'
                        | '：'
                        | '！'
                        | '？'
                        | ','
                        | '.'
                        | ';'
                        | ':'
                        | '!'
                        | '?'
                )
        })
        .collect()
}

/// 回复落盘后的后台抽取。抢不到生成租约就放弃，避免覆盖下一轮。
#[path = "novel_ledger_update.rs"]
mod auto_update;
pub(crate) use auto_update::*;

fn transcript(chat: &ChatFile, limit: usize) -> String {
    let start = chat.messages.len().saturating_sub(limit);
    chat.messages[start..]
        .iter()
        .filter(|message| !message.is_system)
        .filter_map(|message| {
            let text = clip(message.active_text(), 600);
            if text.is_empty() {
                return None;
            }
            let speaker = if message.is_user {
                "玩家".to_string()
            } else {
                "角色".to_string()
            };
            Some(format!("[{speaker}] {text}"))
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn parse_json_object(text: &str) -> Result<Value, String> {
    let start = text.find('{');
    let end = text.rfind('}');
    let Some((start, end)) = start.zip(end).filter(|(start, end)| end > start) else {
        return Err("模型没有返回 JSON 对象".into());
    };
    serde_json::from_str(&text[start..=end]).map_err(|_| "模型返回的 JSON 无法解析".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delta() -> LedgerDelta {
        LedgerDelta {
            props: vec![PropTrack {
                name: "令牌".into(),
                owner: "玩家".into(),
                location: "玩家袖中".into(),
                note: "玩家已收下".into(),
            }],
            facts: vec!["沈照微用剑鞘压住门板".into()],
            promises: vec![PromiseTrack {
                text: "分丹七三".into(),
                from: "沈照微".into(),
                to: "玩家".into(),
                status: "open".into(),
            }],
            private_notes: vec!["她不能让玩家知道半条魔脉".into()],
        }
    }

    #[test]
    fn merges_and_renders_hard_ledger() {
        let mut ledger = NovelLedger::default();
        ledger.merge(delta(), 4);
        let text = ledger.render_for_actor("沈照微");
        assert!(text.contains("令牌：在 玩家 手里"));
        assert!(text.contains("未兑现：沈照微 答应 玩家：分丹七三"));
        assert!(text.contains("你没说出口的念头"));
        assert_eq!(ledger.last_turn, 4);
    }

    #[test]
    fn later_owner_overrides_and_facts_do_not_duplicate() {
        let mut ledger = NovelLedger::default();
        ledger.merge(delta(), 1);
        let update = LedgerDelta {
            props: vec![PropTrack {
                name: "令牌".into(),
                owner: "沈照微".into(),
                location: "靴尖下".into(),
                note: "被踩住".into(),
            }],
            facts: vec!["沈照微用剑鞘压住门板".into(), "门外有人敲门".into()],
            ..Default::default()
        };
        ledger.merge(update, 2);
        assert_eq!(ledger.props.len(), 1);
        assert_eq!(ledger.props[0].owner, "沈照微");
        assert_eq!(ledger.facts.len(), 2);
    }

    #[test]
    fn quoted_prop_name_merges_with_plain_name() {
        let mut ledger = NovelLedger::default();
        ledger.merge(delta(), 1);
        let update = LedgerDelta {
            props: vec![PropTrack {
                name: "“令牌”".into(),
                owner: "玩家".into(),
                location: "袖中".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        ledger.merge(update, 2);
        assert_eq!(ledger.props.len(), 1);
        assert_eq!(ledger.props[0].owner, "玩家");
    }

    #[test]
    fn missing_fields_do_not_clear_old_values() {
        let mut ledger = NovelLedger::default();
        ledger.merge(delta(), 1);
        let update = LedgerDelta {
            props: vec![PropTrack {
                name: "令牌".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        ledger.merge(update, 2);
        assert_eq!(ledger.props[0].owner, "玩家");
        assert_eq!(ledger.props[0].location, "玩家袖中");
    }
}
