// 从 lib.rs 拆出：群聊本身：成员、说话顺序与生成模式。
// 类型与函数原样搬移，use super::* 继承 crate 根的导入，对外路径不变。

use super::*;

/// 多角色群聊。成员按角色卡 id 引用，避免复制角色内容后在两处漂移。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
    /// 可选的群头像 URL；为空时前端用成员首字拼一个。
    pub avatar: Option<String>,
    /// 手动 / 轮转 / 点名 / 随机 / 语义。
    pub speaker_strategy: GroupSpeakerStrategy,
    /// 每个成员的权重与冷却；没有配置的成员按默认权重 1、无冷却。
    pub member_config: BTreeMap<String, GroupMemberConfig>,
    /// 不参与任何发言（包括自动和手动点名）的成员；用于暂时静音。
    pub disabled_members: Vec<String>,
    /// 是否允许同一个角色连续发言。关闭时自动选人会跳过上一位发言者；
    /// 只剩一个可用成员时仍然让它说话，避免群聊卡死。
    pub allow_self_responses: bool,
    /// 自动连发时前端建议的间隔毫秒数；0 表示不等待。
    pub auto_mode_delay_ms: u32,
    /// `generation_mode`：见 [`GroupGenerationMode`]。
    pub generation_mode: GroupGenerationMode,
    /// `generation_mode_join_prefix`：合并角色卡字段时加在每个成员文本前。
    pub generation_mode_join_prefix: String,
    /// `generation_mode_join_suffix`：合并角色卡字段时加在每个成员文本后。
    pub generation_mode_join_suffix: String,
    /// 群收藏标记；只用于列表排序/展示。
    pub fav: bool,
    /// `hide_muted_sprites`；只影响前端是否显示被静音成员。
    pub hide_muted_sprites: bool,
    /// `chat_id` / `chats`：保留群最近会话引用，方便原样往返。
    pub chat_id: Option<String>,
    pub chats: Vec<String>,
    /// 群所属世界；为空表示独立群。
    pub world_id: Option<String>,
    /// 场景名，例如“北境旅店·第二夜”；用于 UI、世界书和场景提示。
    pub scene_name: Option<String>,
    /// 群场景覆盖文本；会进入每位发言者的 system prompt。
    pub scenario: Option<String>,
    /// 场景基础资料：地点、时间、氛围、目标、入场/退场条件、道具、危险与自定义字段。
    /// 只作配置编辑与目录信息，不自动替代 `scenario` 的提示词文本。
    #[serde(default, skip_serializing_if = "SceneProfile::is_empty")]
    pub scene_profile: SceneProfile,
    /// 预留的扩展元数据，不参与生成。
    pub metadata: Value,
}

fn default_allow_self_responses() -> bool {
    false
}

impl Default for Group {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            members: Vec::new(),
            avatar: None,
            speaker_strategy: GroupSpeakerStrategy::default(),
            member_config: BTreeMap::new(),
            disabled_members: Vec::new(),
            allow_self_responses: default_allow_self_responses(),
            auto_mode_delay_ms: 0,
            generation_mode: GroupGenerationMode::default(),
            generation_mode_join_prefix: String::new(),
            generation_mode_join_suffix: String::new(),
            fav: false,
            hide_muted_sprites: false,
            chat_id: None,
            chats: Vec::new(),
            world_id: None,
            scene_name: None,
            scenario: None,
            scene_profile: SceneProfile::default(),
            metadata: Value::Null,
        }
    }
}

impl Group {
    /// 解析本项目的群 JSON。
    pub fn from_json_value(value: &Value) -> Result<Self, serde_json::Error> {
        serde_json::from_value(value.clone())
    }

    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        }
    }

    /// 群聊里允许的下一发言者：成员存在且角色卡还能读到。
    pub fn contains_member(&self, character_id: &str) -> bool {
        self.members.iter().any(|id| id == character_id)
    }

    pub fn is_member_disabled(&self, character_id: &str) -> bool {
        self.disabled_members.iter().any(|id| id == character_id)
    }

    /// 只保留未静音的群成员；自动选人和手动点名都以这个集合为准。
    pub fn enabled_members(&self) -> Vec<&String> {
        self.members
            .iter()
            .filter(|id| !self.is_member_disabled(id))
            .collect()
    }

    /// 按群策略挑下一发言者。`Manual` 不自动挑，返回 `None` 让 API 报错；
    /// `Mention` 从用户输入里找 `@角色`，找不到就退回轮转。
    pub fn pick_speaker(&self, chat: &ChatFile, user_input: &str) -> Option<String> {
        self.pick_speaker_profiled(chat, user_input, &[])
    }

    /// 带角色资料的选人版本。`Smart` 会先看点名，再按语义重合度、权重和冷却
    /// 选人；其余策略保持原有行为，只多支持用显示名点名。
    pub fn pick_speaker_profiled(
        &self,
        chat: &ChatFile,
        user_input: &str,
        profiles: &[GroupMemberProfile],
    ) -> Option<String> {
        self.pick_speaker_rolled(chat, user_input, profiles, 0)
    }

    /// 带重掷参数的选人版本。`roll` 只影响 `Natural`：每次生成换一个值，
    /// 就会重新掷一遍"谁想说话"，与既有约定每次生成重 roll 的行为一致。
    pub fn pick_speaker_rolled(
        &self,
        chat: &ChatFile,
        user_input: &str,
        profiles: &[GroupMemberProfile],
        roll: u64,
    ) -> Option<String> {
        if self.enabled_members().is_empty() {
            return None;
        }
        match self.speaker_strategy {
            GroupSpeakerStrategy::Manual => None,
            GroupSpeakerStrategy::Mention => {
                self.mentioned_member(user_input, profiles).or_else(|| {
                    Some(self.avoid_repeating_speaker(self.round_robin(chat), chat, profiles))
                })
            }
            GroupSpeakerStrategy::RoundRobin => {
                Some(self.avoid_repeating_speaker(self.round_robin(chat), chat, profiles))
            }
            GroupSpeakerStrategy::Random => {
                Some(self.avoid_repeating_speaker(self.random_speaker(chat), chat, profiles))
            }
            GroupSpeakerStrategy::Natural => Some(self.avoid_repeating_speaker(
                self.natural_speaker(chat, user_input, profiles, roll),
                chat,
                profiles,
            )),
            GroupSpeakerStrategy::Smart => {
                if let Some(member) = self.mentioned_member(user_input, profiles) {
                    return Some(member);
                }
                Some(self.avoid_repeating_speaker(
                    self.smart_speaker(chat, user_input, profiles),
                    chat,
                    profiles,
                ))
            }
        }
    }

    /// 关闭“允许同一角色连续发言”后，所有自动策略都跳过上一位发言者。
    /// 只剩一个可用成员时保留它，避免群聊卡死；显式点名不经过这里。
    fn avoid_repeating_speaker(
        &self,
        picked: String,
        chat: &ChatFile,
        profiles: &[GroupMemberProfile],
    ) -> String {
        if self.allow_self_responses || picked.is_empty() {
            return picked;
        }
        let members = self.enabled_members();
        if members.len() <= 1 {
            return picked;
        }
        if self.last_speaker_id(chat, profiles).as_deref() != Some(picked.as_str()) {
            return picked;
        }
        members
            .iter()
            .position(|member| **member == picked)
            .map(|index| members[(index + 1) % members.len()].clone())
            .unwrap_or(picked)
    }

    fn round_robin(&self, chat: &ChatFile) -> String {
        let members = self.enabled_members();
        if members.is_empty() {
            return String::new();
        }
        let spoken = chat
            .messages
            .iter()
            .filter(|m| !m.is_user && !m.is_system)
            .count();
        members[spoken % members.len()].clone()
    }

    /// 不引入随机数依赖：用消息量 + 成员列表做确定性混合，至少不会永远同一个人。
    fn random_speaker(&self, chat: &ChatFile) -> String {
        let members = self.enabled_members();
        if members.is_empty() {
            return String::new();
        }
        let mut seed = chat.messages.len() as u64;
        for (i, member) in members.iter().enumerate() {
            seed ^= (i as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            seed ^= member.len() as u64;
        }
        let index = (seed % members.len() as u64) as usize;
        members[index].clone()
    }

    fn member_label(&self, member: &str, profiles: &[GroupMemberProfile]) -> String {
        profiles
            .iter()
            .find(|profile| profile.id == member)
            .map(|profile| profile.name.clone())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| member.to_string())
    }

    fn mentioned_member(
        &self,
        user_input: &str,
        profiles: &[GroupMemberProfile],
    ) -> Option<String> {
        let lower = user_input.to_lowercase();
        for member in self.enabled_members() {
            let mut names = vec![member.as_str()];
            if let Some(profile) = profiles.iter().find(|profile| profile.id == *member) {
                names.push(profile.name.as_str());
            }
            for name in names {
                let name = name.trim();
                if !name.is_empty() && lower.contains(&format!("@{}", name.to_lowercase())) {
                    return Some(member.clone());
                }
            }
        }
        None
    }

    fn turns_since_spoken(
        &self,
        chat: &ChatFile,
        member: &str,
        profiles: &[GroupMemberProfile],
    ) -> Option<usize> {
        let display = self.member_label(member, profiles).to_lowercase();
        let id = member.to_lowercase();
        let mut turns = 0;
        for message in chat.messages.iter().rev() {
            if message.is_user || message.is_system {
                continue;
            }
            let name = message.name.trim().to_lowercase();
            if name == display || name == id {
                return Some(turns);
            }
            turns += 1;
        }
        None
    }

    fn last_speaker_id(&self, chat: &ChatFile, profiles: &[GroupMemberProfile]) -> Option<String> {
        for message in chat.messages.iter().rev() {
            if message.is_user || message.is_system || message.active_text().trim().is_empty() {
                continue;
            }
            if let Some(id) = message.speaker_id()
                && self.contains_member(id)
            {
                return Some(id.to_string());
            }
            let name = message.name.trim().to_lowercase();
            if let Some(profile) = profiles.iter().find(|profile| {
                profile.id.to_lowercase() == name || profile.name.trim().to_lowercase() == name
            }) {
                return Some(profile.id.clone());
            }
        }
        None
    }

    /// 最近一条 NPC 台词里直接点到的成员，取正文里最靠前的一个。
    ///
    /// 只按显示名匹配，且至少两个字；该条的发言者本人不算被点名。
    fn addressed_in_last_line(
        &self,
        chat: &ChatFile,
        profiles: &[GroupMemberProfile],
        eligible: &[&String],
    ) -> Option<String> {
        let last = chat.messages.iter().rev().find(|message| {
            !message.is_user && !message.is_system && !message.active_text().trim().is_empty()
        })?;
        let text = last.active_text();
        let speaker = last.speaker_id().map(str::to_string).or_else(|| {
            let name = last.name.trim().to_lowercase();
            if name.is_empty() {
                return None;
            }
            profiles
                .iter()
                .find(|profile| {
                    profile.id.to_lowercase() == name || profile.name.trim().to_lowercase() == name
                })
                .map(|profile| profile.id.clone())
        });
        let mut best: Option<(usize, String)> = None;
        for member in eligible {
            if speaker.as_deref() == Some(member.as_str()) {
                continue;
            }
            let name = profiles
                .iter()
                .find(|profile| profile.id == **member)
                .map(|profile| profile.name.trim().to_string())
                .filter(|name| name.chars().count() >= 2)
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            if let Some(position) = text.find(&name)
                && best
                    .as_ref()
                    .map(|(best_position, _)| position < *best_position)
                    .unwrap_or(true)
            {
                best = Some((position, (*member).clone()));
            }
        }
        best.map(|(_, member)| member)
    }

    fn eligible_members<'a>(
        &'a self,
        chat: &ChatFile,
        profiles: &'a [GroupMemberProfile],
    ) -> Vec<&'a String> {
        let enabled = self.enabled_members();
        if enabled.is_empty() {
            return enabled;
        }
        let mut eligible: Vec<_> = enabled
            .into_iter()
            .filter(|member| {
                let cooldown = self
                    .member_config
                    .get((*member).as_str())
                    .map(|config| config.cooldown)
                    .unwrap_or(0);
                self.turns_since_spoken(chat, member, profiles)
                    .map(|turns| turns >= cooldown as usize)
                    .unwrap_or(true)
            })
            .collect();
        // 全员都在冷却时仍然要能开口，否则聊天会卡死。
        if eligible.is_empty() {
            eligible = self.enabled_members();
        }
        if !self.allow_self_responses
            && eligible.len() > 1
            && let Some(last) = self.last_speaker_id(chat, profiles)
        {
            eligible.retain(|member| **member != last);
        }
        eligible
    }

    fn smart_speaker(
        &self,
        chat: &ChatFile,
        user_input: &str,
        profiles: &[GroupMemberProfile],
    ) -> String {
        let eligible = self.eligible_members(chat, profiles);
        // 上一句台词里被直接点到的人先接话：何守拙说“赵怀灯，牌背立刻报”，
        // 下一句就该是赵怀灯，而不是重新随机。
        if let Some(addressed) = self.addressed_in_last_line(chat, profiles, &eligible) {
            return addressed;
        }
        let tokens = semantic_tokens(user_input);
        let mut best_score = 0;
        let mut scored = Vec::with_capacity(eligible.len());
        for member in eligible {
            let profile = profiles.iter().find(|profile| profile.id == *member);
            let score = profile
                .map(|profile| semantic_score(profile, &tokens))
                .unwrap_or(0);
            best_score = best_score.max(score);
            scored.push((member, score));
        }
        let candidates: Vec<_> = scored
            .into_iter()
            .filter(|(_, score)| best_score == 0 || *score == best_score)
            .map(|(member, _)| member)
            .collect();
        let seed = event_seed(chat, user_input, &self.members);
        self.weighted_pick(&candidates, seed)
    }

    fn weighted_pick(&self, candidates: &[&String], seed: u64) -> String {
        self.weighted_pick_by(candidates, seed, |member| {
            self.member_config
                .get(member)
                .map(GroupMemberConfig::normalized_weight)
                .unwrap_or(1)
        })
    }

    /// 按调用方给的权重挑选；权重至少按 1 计，避免某个候选人权重为 0 后永远拿不到。
    fn weighted_pick_by(
        &self,
        candidates: &[&String],
        seed: u64,
        weight_of: impl Fn(&str) -> u32,
    ) -> String {
        if candidates.is_empty() {
            return String::new();
        }
        let weights: Vec<u64> = candidates
            .iter()
            .map(|member| u64::from(weight_of(member.as_str()).max(1)))
            .collect();
        let total: u64 = weights.iter().sum();
        if total == 0 {
            return (*candidates[0]).clone();
        }
        let mut point = seed % total;
        for (member, weight) in candidates.iter().zip(weights.iter()) {
            if point < *weight {
                return (*member).clone();
            }
            point -= *weight;
        }
        (*candidates.last().expect("non-empty candidates")).clone()
    }

    /// 成员每轮想说话的概率；没有配置时按默认 50%。
    fn talkativeness_of(&self, member: &str) -> u32 {
        self.member_config
            .get(member)
            .map(GroupMemberConfig::activation_percent)
            .unwrap_or(GroupMemberConfig::default().activation_percent())
    }

    /// 既有约定 `NATURAL` 的选人口径：
    /// 1. 每个可用成员按 `talkativeness` 掷一次，掷中的进"想说话"集合；
    /// 2. 集合非空时按 talkativeness 加权挑一位先说；
    /// 3. 没人掷中时退回到 talkativeness > 0 的成员里挑，保证这一轮有人接话。
    fn natural_speaker(
        &self,
        chat: &ChatFile,
        user_input: &str,
        profiles: &[GroupMemberProfile],
        roll: u64,
    ) -> String {
        let eligible = self.eligible_members(chat, profiles);
        if eligible.is_empty() {
            return String::new();
        }
        let mut state =
            event_seed(chat, user_input, &self.members) ^ roll.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut activated: Vec<&String> = Vec::new();
        for member in &eligible {
            let (value, next) = splitmix(state);
            state = next;
            if value % 100 < u64::from(self.talkativeness_of(member)) {
                activated.push(*member);
            }
        }
        if !activated.is_empty() {
            return self
                .weighted_pick_by(&activated, state, |member| self.talkativeness_of(member));
        }
        let talkative: Vec<&String> = eligible
            .iter()
            .copied()
            .filter(|member| self.talkativeness_of(member) > 0)
            .collect();
        if talkative.is_empty() {
            return self.weighted_pick(&eligible, state);
        }
        self.weighted_pick_by(&talkative, state, |member| self.talkativeness_of(member))
    }
}

/// 一个 splitmix64 步进：返回掷点和新状态，用来在确定种子上取一串相互独立的掷点。
fn splitmix(state: u64) -> (u64, u64) {
    let state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    (z ^ (z >> 31), state)
}

fn event_seed(chat: &ChatFile, user_input: &str, members: &[String]) -> u64 {
    let mut seed = chat.messages.len() as u64;
    for byte in user_input.bytes() {
        seed = seed.wrapping_mul(131).wrapping_add(byte as u64);
    }
    for (index, member) in members.iter().enumerate() {
        seed ^= (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        seed ^= member.len() as u64;
    }
    seed
}

fn semantic_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut ascii = String::new();
    let mut cjk = String::new();
    let flush_ascii = |ascii: &mut String, tokens: &mut Vec<String>| {
        let token = ascii.trim().to_lowercase();
        if token.len() >= 2 && !tokens.contains(&token) {
            tokens.push(token);
        }
        ascii.clear();
    };
    let flush_cjk = |cjk: &mut String, tokens: &mut Vec<String>| {
        let chars: Vec<char> = cjk.chars().collect();
        if chars.is_empty() {
            return;
        }
        for ch in &chars {
            let token = ch.to_string();
            if !SEMANTIC_STOPWORDS.contains(&token.as_str()) && !tokens.contains(&token) {
                tokens.push(token);
            }
        }
        for window in chars.windows(2) {
            let token = window.iter().collect::<String>();
            if !SEMANTIC_STOPWORDS.contains(&token.as_str()) && !tokens.contains(&token) {
                tokens.push(token);
            }
        }
        cjk.clear();
    };
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            flush_cjk(&mut cjk, &mut tokens);
            ascii.push(ch);
        } else if is_cjk(ch) {
            flush_ascii(&mut ascii, &mut tokens);
            cjk.push(ch);
        } else {
            flush_ascii(&mut ascii, &mut tokens);
            flush_cjk(&mut cjk, &mut tokens);
        }
    }
    flush_ascii(&mut ascii, &mut tokens);
    flush_cjk(&mut cjk, &mut tokens);
    tokens
}

const SEMANTIC_STOPWORDS: &[&str] = &[
    "继续", "怎么", "什么", "一下", "我们", "你们", "现在", "这里", "可以", "真的", "然后", "还是",
    "就是", "这个", "那个", "的", "了", "在", "有", "是", "我", "你", "他", "她",
];

fn is_cjk(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF
    )
}

fn semantic_score(profile: &GroupMemberProfile, tokens: &[String]) -> u32 {
    if tokens.is_empty() {
        return 0;
    }
    let searchable = profile.searchable_text();
    let mut score: u32 = tokens
        .iter()
        .filter(|token| searchable.contains(token.as_str()))
        .count() as u32;
    let name = profile.name.to_lowercase();
    if !name.is_empty() && tokens.iter().any(|token| name.contains(token)) {
        score += 4;
    }
    score
}
