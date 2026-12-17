//! 偏离检测：视角漂移、舞台/角色混淆与生造地点词。

use super::*;

impl SceneLedger {
    pub(super) fn detect_pov_drift(&mut self, replies: &[&ChatMessage], turn: usize) {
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

    pub(super) fn detect_stage_drift(&mut self, replies: &[&ChatMessage], turn: usize) {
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

    pub(super) fn detect_role_confusion(&mut self, replies: &[&ChatMessage], turn: usize) {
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

    pub(super) fn known_stage_text(&self) -> String {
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
    pub(super) fn uncertain_stage_mention(&self, text: &str) -> bool {
        ["听说", "传闻", "没查过", "谁说的", "哪来的", "谣言", "凭空"]
            .iter()
            .any(|marker| text.contains(marker))
            || (text.contains("什么") && text.contains("炸"))
            || (text.contains("不得") && (text.contains("开炉") || text.contains("丹房")))
    }

    pub(super) fn invented_stage_terms(&self, text: &str) -> Vec<String> {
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
}
