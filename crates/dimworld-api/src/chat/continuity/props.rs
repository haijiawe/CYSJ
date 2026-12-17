//! 道具与行动一致性：归属冲突、交接、隐含接取与重复动作检测。

use super::*;

impl SceneLedger {
    /// 用户这一句自称“把图纸卷起来/拿起怀表”时，先看账本里这件东西
    /// 最后在谁手里。若在别人手里且用户没写“从/接过/借”，这一拍要先接住，
    /// 不能让角色当作玩家一直拿着。
    pub(super) fn detect_user_action_conflicts(&mut self, input: &str, turn: usize) {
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

    pub(super) fn item_in_clause(&self, clause: &str) -> Option<String> {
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
    pub(super) fn item_holder(&self, item: &str) -> Option<String> {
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
    pub(super) fn detect_user_action_duplication(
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
    pub(super) fn detect_unregistered_props(&mut self, replies: &[&ChatMessage], turn: usize) {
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
    pub(super) fn update_mood(&mut self, replies: &[&ChatMessage], turn: usize) {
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

    pub(super) fn record_openings(&mut self, replies: &[&ChatMessage], turn: usize) {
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

    pub(super) fn monotone_openings(&self) -> bool {
        self.recent_openings
            .iter()
            .filter(|opening| opening.text.starts_with('我'))
            .count()
            >= 2
    }

    pub(super) fn repeated_openings(&self) -> bool {
        self.recent_openings.windows(2).any(|pair| {
            let left: Vec<char> = pair[0].text.chars().take(4).collect();
            let right: Vec<char> = pair[1].text.chars().take(4).collect();
            left.len() >= 4 && left == right
        })
    }

    /// 玩家有时不写“从她手里接过”，直接写“我把图纸卷起来”；
    /// 只要角色这一拍承认纸已经不在自己身上（“内衬空了一块”“没按到纸”），
    /// 就把这条硬冲突消掉，并把归属改成玩家。不能把角色的“承认”继续当成没接住。
    pub(super) fn resolve_implicit_take(&mut self, replies: &[&ChatMessage], turn: usize) {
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
    pub(super) fn set_prop_owner(&mut self, name: &str, owner: &str, note: String) {
        for item in &mut self.props {
            if prop_names_match(&item.name, name) {
                item.owner = owner.to_string();
                item.note = note.clone();
            }
        }
    }

    /// 旧账本可能把“图纸/施工图”分别记成不同归属；同一件东西不能有两个主人。
    /// 只要其中一个叫法已经归玩家，就统一归玩家，否则取第一个非空归属。
    pub(super) fn normalize_prop_aliases(&mut self) {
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
    pub(super) fn clear_prop_user_take_conflicts(&mut self, name: &str) {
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

    pub(super) fn detect_prop_handoff(&mut self, replies: &[&ChatMessage], turn: usize) {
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
}
