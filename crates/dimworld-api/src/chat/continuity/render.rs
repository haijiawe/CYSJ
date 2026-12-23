//! 面向演员、旁白、导演的账本渲染与约束输出。

use super::*;


#[path = "render_views.rs"]
mod views;

impl SceneLedger {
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

    pub(super) fn trim(&mut self) {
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
