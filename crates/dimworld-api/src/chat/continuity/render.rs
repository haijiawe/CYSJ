//! 面向演员、旁白、导演的账本渲染与约束输出。

use super::*;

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
