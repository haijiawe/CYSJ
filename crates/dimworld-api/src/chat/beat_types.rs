//! 一拍调度契约、变化卡与群聊账号本的持久化类型。

use super::*;

/// 单聊一拍的内在调度。字段都短，只给演员看，不进入正文。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct BeatContract {
    pub driver: String,
    pub want: String,
    pub obstacle: String,
    pub tactic: String,
    pub subtext: String,
    pub knowledge_gap: String,
    pub change: String,
    pub exit_pressure: String,
}

impl BeatContract {
    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        let contract = Self {
            driver: field(object, "driver"),
            want: field(object, "want"),
            obstacle: field(object, "obstacle"),
            tactic: field(object, "tactic"),
            subtext: field(object, "subtext"),
            knowledge_gap: field(object, "knowledge_gap"),
            change: field(object, "change"),
            exit_pressure: field(object, "exit_pressure"),
        };
        contract.is_useable().then_some(contract)
    }

    /// 至少要有“想要什么、用什么手段、改变了什么”，否则这张牌只会污染提示词。
    pub(crate) fn is_useable(&self) -> bool {
        !self.want.is_empty() && !self.tactic.is_empty() && !self.change.is_empty()
    }

    /// 给演员的调度注。不要把字段名或“潜台词”写进正文。
    pub(crate) fn render_actor_note(&self) -> String {
        let mut lines = vec!["【这一拍的调度】只有你能看见。".to_string()];
        let mut push = |label: &str, value: &str| {
            if !value.trim().is_empty() {
                lines.push(format!("- {label}：{}", value.trim()));
            }
        };
        push("谁先动", &self.driver);
        push("你此刻要什么", &self.want);
        push("什么挡着你", &self.obstacle);
        push("你用的手段", &self.tactic);
        push("你不会说出口的", &self.subtext);
        push("你不知道或误以为", &self.knowledge_gap);
        push("这一拍必须改变", &self.change);
        push("留下的新压力", &self.exit_pressure);
        lines.push(
            "这不是台词。不要把“要什么、手段、潜台词”写出来；用动作、物件、停顿、答非所问、改口演出来。不要替玩家做决定，也不要解释给玩家听。"
                .to_string(),
        );
        lines.join("\n")
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct BeatCard {
    pub turn: usize,
    pub want: String,
    pub change: String,
    pub exit_pressure: String,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct BeatMemory {
    pub turn: usize,
    pub latest: BeatContract,
    pub issues: Vec<String>,
    pub history: Vec<BeatCard>,
}

/// 群聊里每个角色一份独立的变化卡历史，按角色 id 存。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct GroupBeatMemory {
    pub actors: std::collections::BTreeMap<String, BeatMemory>,
}

impl GroupBeatMemory {
    pub(crate) fn load(chat: &ChatFile) -> Option<Self> {
        let value = chat
            .header
            .get("chat_metadata")?
            .get("dimworld_group_beat")?
            .clone();
        serde_json::from_value(value).ok()
    }

    pub(crate) fn render_for_actor(&self, actor_id: &str) -> Option<String> {
        self.actors
            .get(actor_id)
            .and_then(BeatMemory::render_memory_note)
    }
}

impl BeatMemory {
    pub(crate) fn load(chat: &ChatFile) -> Option<Self> {
        let value = chat
            .header
            .get("chat_metadata")?
            .get("dimworld_beat")?
            .clone();
        serde_json::from_value(value).ok()
    }

    pub(crate) fn render_memory_note(&self) -> Option<String> {
        if self.history.is_empty() && self.issues.is_empty() {
            return None;
        }
        let mut lines = vec!["【最近几拍的变化卡】".to_string()];
        for card in self.history.iter().rev().take(5).rev() {
            let want = truncate_chars(&card.want, 24);
            let change = truncate_chars(&card.change, 34);
            let exit = truncate_chars(&card.exit_pressure, 24);
            if want.is_empty() && change.is_empty() {
                continue;
            }
            let mut line = format!("第{}拍：{}", card.turn, want);
            if !change.is_empty() {
                line.push_str(" → ");
                line.push_str(&change);
            }
            if !exit.is_empty() {
                line.push_str("；留下：");
                line.push_str(&exit);
            }
            lines.push(format!("- {line}"));
        }
        if !self.issues.is_empty() {
            lines.push(format!(
                "【上一拍编辑意见】{}。这一拍要避开，不要重演同一个问题。",
                self.issues.join("；")
            ));
        }
        Some(lines.join("\n"))
    }
}
