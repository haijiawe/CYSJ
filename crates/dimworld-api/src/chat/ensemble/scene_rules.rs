// 从 ensemble.rs 拆出的辅助实现：函数体原样搬移，只把可见性放宽给父模块。

use super::*;

pub(super) fn ensemble_rules(multi_mode: bool) -> String {
    if !multi_mode {
        return ENSEMBLE_RULES.to_string();
    }
    ENSEMBLE_RULES
        .replace(
            "他先开口。你会在 [本轮已说] 里看到同一轮前面的人说了什么；主接话人已经说了，你默认让话；他没开口，才轮到你判断。",
            "他先开口。你会在 [本轮已说] 里看到同一轮前面的人说了什么；这一轮最多两三个人接话，但不是每个人都必须说；其他人只有明确补充、反对或追问才开口，否则 pass。",
        )
        .replace(
            "如果玩家没有点你的名字，而另一个在场角色已经能回答，你默认 pass；只有你要纠正一个确定错误、阻止他暴露你的秘密，才插话；不要补充背景，不要抢答。",
            "如果玩家没有点你的名字，但你有明确补充、反对或追问，可以插一句；不要为了热闹开口，不要抢答别人已经明确回答的问题。",
        )
}

pub(super) fn perspective_actor_note(perspective: ScenePerspective) -> &'static str {
    match perspective {
        ScenePerspective::FirstPerson => {
            "[视角] 这一场是第一人称在场：玩家和你都在场内。你只知道自己的感官、记忆和立场；旁白只写玩家能感知到的画面。不要因为旁白写了什么，就把它变成你的知识。\n\n"
        }
        ScenePerspective::ThirdLimited => {
            "[视角] 这一场是第三人称有限：镜头跟随玩家或当前焦点人物，但你仍然只是自己的第一人称。你只能知道自己在场听见、看见的事，镜头外的内容不自动成为你的知识。\n\n"
        }
        ScenePerspective::ThirdOmniscient => {
            "[视角] 这一场旁白可能是第三人称全知镜头，但你仍然只是自己的第一人称。旁白写到的其他线程、别人心理，不自动成为你的知识；你只能依据自己在场感知到的部分说话。\n\n"
        }
    }
}

pub(super) fn ensemble_author_note(
    stage: Option<&str>,
    private: bool,
    multi_mode: bool,
    perspective: ScenePerspective,
) -> String {
    let mut note = String::new();
    if let Some(stage) = stage.map(str::trim).filter(|stage| !stage.is_empty()) {
        note.push_str("[当前舞台]\n");
        note.push_str(stage);
        note.push_str("\n\n");
    }
    if private {
        note.push_str("这是悄悄话，只有你和玩家知道；群里其他人听不到。\n\n");
    }
    note.push_str(perspective_actor_note(perspective));
    note.push_str(&ensemble_rules(multi_mode));
    note.push_str(
        "\n[舞台字段] 玩家明确要求“低声 / 耳语 / 只让某人听见”时，必须把这句话写成 JSON 的 `aside:true` 和 `to:\"目标名\"`；只在正文里写“压低声音”不算执行指令。\n",
    );
    note.push('\n');
    if multi_mode {
        note.push_str(
            "\n[多人接话模式]\n\
             这一轮允许两三个人接话，但不是每个人都必须说。主接话人先说；其他人只有明确补充、反对或追问才开口，否则 pass。\n\
             每人仍然只写自己的动作和台词，不要替别人说话。\n",
        );
    }
    note
}

/// 把“你是主接话人 / 你本轮让话”压成一句具体指令，贴在通用规则后面。
/// 每个演员的上下文独立，但都知道同一个主接话人，避免三个人同时抢答。
pub(super) fn actor_baton_note(
    note: &str,
    is_baton: bool,
    baton_name: &str,
    multi_mode: bool,
    must_reply: bool,
    reaction_only: bool,
    reaction_required: bool,
) -> String {
    let lock = "[角色锁定] 你只扮演当前角色一个人，不是旁白。只写自己的第一人称动作和台词；不要写其他角色的动作、台词、心理或旁白，不要用“他/她”叙述别人。\n\n";
    if reaction_only {
        let requirement = if reaction_required {
            "这一轮是导演要求，不能 pass：必须输出 speak:true。只写一个具体动作（用括号），或一句不超过20字的话；不要回答玩家的问题。"
        } else {
            "有反应就给一个；没有就 pass。"
        };
        format!(
            "{lock}[本轮你只做反应] 主接话人是{baton_name}，玩家在跟别人说话。你不是被点名的人：只写一个即时反应，一句很短的口语（不超过20字）、一个具体动作（用括号），或对另一个在场角色低声一句；不要回答玩家的问题，不要补充背景，不要解释，不要抢话。{requirement}\n\n{note}"
        )
    } else if is_baton {
        let extra = if must_reply {
            "这一轮你必须先开口。账本里有未结问题或连续性问题时，先处理它，再回应玩家；不能换话题，也不能用动作带过。其他在场角色可能接话。"
        } else {
            "你可以开口；如果只是短反应或没有新内容，也可以 pass。其他在场角色可能接话。"
        };
        format!("{lock}[本轮主接话] 主接话人是你。{extra}\n\n{note}")
    } else if multi_mode {
        format!(
            "{lock}[本轮主接话] 主接话人是{baton_name}。他先开口；这一轮允许少量插话，你有明确补充、反对或追问才开口，否则 pass。只写自己的回应，不要替别人说话。\n\n{note}"
        )
    } else {
        format!(
            "{lock}[本轮主接话] 主接话人是{baton_name}。他先开口；他开口后你默认 pass，只有必须纠正、阻止泄密或追问才插话。如果他没有开口，就轮到你判断。\n\n{note}"
        )
    }
}

pub(super) fn scene_present_ids(
    state: &ApiState,
    group: &Group,
    chat: &ChatFile,
    allowed_locations: &[String],
) -> Vec<String> {
    let present = director::present_names(chat);
    // 分场之后，`director.present` 只记录玩家当前地点的人，不能拿它当
    // 全员名单：玩家回到齿轮室时，霍恩/福斯会被这份旧名单筛掉。只要
    // `actor_locations` 已经建立，在场的唯一依据就是“谁被钉在这个地点”。
    let has_actor_locations = chat
        .scene_state()
        .map(|scene| !scene.actor_locations.is_empty())
        .unwrap_or(false);
    group
        .members
        .iter()
        .filter(|id| {
            if present.is_empty() || has_actor_locations {
                return true;
            }
            state
                .engine
                .store
                .load_character(id)
                .map(|card| present.iter().any(|name| name == &card.name))
                .unwrap_or(false)
        })
        .filter(|id| {
            allowed_locations.is_empty()
                || scene::actor_location(chat, id).trim().is_empty()
                || allowed_locations
                    .iter()
                    .any(|location| scene::same_place(&scene::actor_location(chat, id), location))
        })
        .cloned()
        .collect()
}

pub(super) fn resolve_scene_cast(
    state: &ApiState,
    group: &Group,
    chat: &ChatFile,
    requested: &[String],
    private_to: Option<&str>,
    allowed_locations: &[String],
) -> Result<SceneCast, ApiError> {
    let present = scene_present_ids(state, group, chat, allowed_locations);
    if let Some(target) = private_to {
        if !present.is_empty() && !present.iter().any(|id| id == target) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "悄悄话对象不在当前场景",
            ));
        }
        return Ok(SceneCast {
            cast: vec![target.to_string()],
            present,
        });
    }
    let explicit: Vec<String> = requested
        .iter()
        .map(|id| id.trim())
        .filter(|id| !id.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    let mut cast = Vec::new();
    for id in if explicit.is_empty() {
        group.members.clone()
    } else {
        explicit.clone()
    } {
        if !group.contains_member(&id) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("发言者 {id} 不在这个群聊里"),
            ));
        }
        if !present.iter().any(|present_id| present_id == &id) {
            if explicit.is_empty() {
                continue;
            }
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("发言者 {id} 不在当前场景"),
            ));
        }
        if group.is_member_disabled(&id) {
            if explicit.is_empty() {
                continue;
            }
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("发言者 {id} 已被静音，请先取消静音"),
            ));
        }
        let auto_speak = state
            .engine
            .store
            .load_actor(&id)
            .map(|actor| actor.auto_speak)
            .unwrap_or(true);
        if explicit.is_empty() && !auto_speak {
            continue;
        }
        if !cast.contains(&id) {
            cast.push(id);
        }
    }
    if cast.is_empty() {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "这一轮没有可接话的在场演员；检查静音、自动发言和当前场景",
        ));
    }
    Ok(SceneCast { cast, present })
}

pub(super) fn resolve_scene_addressees(
    input: &str,
    actor_names: &[String],
    last_actor_name: Option<&str>,
) -> SceneAddressees {
    let explicit = addressed_speakers(input, actor_names);
    let group = is_group_addressed(input);
    let singular_you = has_singular_you(input);
    let names = if !explicit.is_empty() {
        explicit
    } else if !group && singular_you {
        last_actor_name
            .map(|name| vec![name.to_string()])
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let expects_reply = !names.is_empty() || group || looks_like_prompt(input);
    SceneAddressees {
        names,
        group,
        expects_reply,
    }
}

pub(super) fn is_group_addressed(input: &str) -> bool {
    [
        "你们",
        "大家",
        "各位",
        "诸位",
        "你们俩",
        "你们两个",
        "都说说",
        "都来",
    ]
    .iter()
    .any(|marker| input.contains(marker))
}

/// “你们”不算单数“你”；“您”也算单数。
pub(super) fn has_singular_you(input: &str) -> bool {
    let chars: Vec<char> = input.chars().collect();
    chars.iter().enumerate().any(|(index, ch)| {
        (*ch == '你' || *ch == '您')
            && chars
                .get(index + 1)
                .map(|next| *next != '们')
                .unwrap_or(true)
    })
}

pub(super) fn is_short_reaction(input: &str) -> bool {
    let trimmed = input.trim_matches(|ch: char| {
        ch.is_whitespace()
            || matches!(
                ch,
                '，' | ',' | '。' | '.' | '！' | '!' | '？' | '?' | '；' | ';' | '：' | ':'
            )
    });
    !trimmed.is_empty() && trimmed.chars().count() <= 4 && !looks_like_prompt(trimmed)
}

pub(super) fn looks_like_prompt(input: &str) -> bool {
    if input.contains('?') || input.contains('？') {
        return true;
    }
    [
        "吗",
        "呢",
        "么",
        "嘛",
        "咋",
        "怎么",
        "为什么",
        "为啥",
        "什么",
        "谁",
        "哪",
        "多少",
        "几点",
        "是不是",
        "能不能",
        "要不要",
        "有没有",
        "行不行",
        "好不好",
        "说说",
        "讲讲",
        "告诉我",
        "解释",
        "回答",
    ]
    .iter()
    .any(|marker| input.contains(marker))
}

pub(super) fn normalize_reply_to(
    raw: Option<&str>,
    speaker_name: &str,
    actor_names: &[String],
    user_name: &str,
) -> Option<String> {
    let raw = raw?.trim().trim_matches(|ch: char| {
        ch.is_whitespace() || matches!(ch, '“' | '”' | '"' | '\'' | '「' | '」')
    });
    let mut value = raw;
    for prefix in ["回复", "回", "对", "@"] {
        if let Some(rest) = value.strip_prefix(prefix) {
            value = rest.trim();
            break;
        }
    }
    if value.is_empty() || value == speaker_name {
        return None;
    }
    if matches!(value, "玩家" | "User" | "user" | "你" | "您") {
        return Some(user_name.to_string());
    }
    if let Some(name) = actor_names.iter().find(|name| {
        !name.trim().is_empty() && (value == name.as_str() || value.starts_with(name.as_str()))
    }) {
        return Some(name.clone());
    }
    None
}

/// 玩家是否明确下了“低声 / 耳语 / 只让某人听见”的舞台指令。
/// 注意：玩家也可能只是在转述“刚才某人低声说了什么”，那不是舞台指令。
pub(super) fn is_low_voice_instruction(input: &str) -> bool {
    let text = input.trim();
    if text.contains("低声下气") {
        return false;
    }
    // 过去时/追问句：在问已经发生的低声话，不是让角色现在压低声音。
    if [
        "刚才",
        "刚刚",
        "方才",
        "之前",
        "上次",
        "说了什么",
        "说了句",
        "说过",
        "问你",
        "听见了吗",
        "听见什么",
        "听见没有",
        "听到了吗",
        "听到什么",
        "听到没有",
    ]
    .iter()
    .any(|marker| text.contains(marker))
    {
        return false;
    }
    let low_voice = text.contains("低声")
        || text.contains("耳语")
        || text.contains("压低声音")
        || text.contains("小声")
        || (text.contains("只让") && (text.contains("听见") || text.contains("听到")));
    if !low_voice {
        return false;
    }
    // 只认当前拍能执行的第二人称/祈使说法；第三人称叙述不在这里猜。
    text.starts_with('你')
        || text.starts_with("低声")
        || text.starts_with("小声")
        || text.starts_with("耳语")
        || text.starts_with('对')
        || text.starts_with('给')
        || text.starts_with("只让")
        || text.starts_with("只对")
        || text.contains("你压低声音")
        || text.contains("你低声")
        || text.contains("你小声")
        || text.contains("你耳语")
        || text.contains("告诉我")
        || text.contains("说给我")
}

pub(super) fn first_mentioned(text: &str, names: &[String]) -> Option<String> {
    names
        .iter()
        .filter(|name| !name.trim().is_empty())
        .filter_map(|name| text.find(name).map(|index| (index, name.clone())))
        .min_by_key(|(index, _)| *index)
        .map(|(_, name)| name)
}

/// 从玩家输入里抽“低声给谁听”。只认明确的舞台说法，
/// 不从角色台词或普通对话里猜。
pub(super) fn requested_aside_target(
    input: &str,
    names: &[String],
    user_name: &str,
) -> Option<String> {
    if !is_low_voice_instruction(input) {
        return None;
    }
    let mut candidates = names.to_vec();
    if !user_name.trim().is_empty() {
        candidates.push(user_name.to_string());
        // 玩家常用“我 / 玩家”指自己；落到存储时统一成 user_name。
        for alias in ["我", "玩家"] {
            if !candidates.iter().any(|existing| existing == alias) {
                candidates.push(alias.to_string());
            }
        }
    }
    let canonical = |name: String| {
        if name == "我" || name == "玩家" {
            user_name.to_string()
        } else {
            name
        }
    };
    // “只让沈照微一个人听见”“只对陆无咎说”这类最明确。
    for marker in [
        "只让",
        "只给",
        "只对",
        "单独对",
        "单独给",
        "私下对",
        "私下给",
        "告诉",
        "说给",
    ] {
        if let Some(index) = input.find(marker) {
            let rest = &input[index + marker.len()..];
            if let Some(name) = first_mentioned(rest, &candidates) {
                return Some(canonical(name));
            }
        }
    }
    // “对沈照微低声说”“在沈照微耳边”这类常见变体。
    if let Some(index) = input.find("耳边").or_else(|| input.find("耳畔")) {
        let before = &input[..index];
        let nearest = candidates
            .iter()
            .filter(|name| !name.trim().is_empty())
            .filter_map(|name| before.rfind(name).map(|pos| (pos, name.clone())))
            .max_by_key(|(pos, _)| *pos)
            .map(|(_, name)| canonical(name));
        if nearest.is_some() {
            return nearest;
        }
    }
    for marker in ["对", "给"] {
        if let Some(index) = input.find(marker) {
            let rest = &input[index + marker.len()..];
            if let Some(name) = first_mentioned(rest, &candidates) {
                return Some(canonical(name));
            }
        }
    }
    None
}

/// 一句低声话的听觉范围：说话人自己，加上唯一的目标。
/// 目标是玩家时用 `user` 作为哨兵，前端仍然能看到这条演出；
/// 但其他演员的上下文会把它过滤掉。
pub(super) fn aside_earshot(
    speaker_id: &str,
    target: &str,
    actor_ids_by_name: &[(String, String)],
    user_name: &str,
) -> Option<Vec<String>> {
    if target == user_name {
        return Some(vec![speaker_id.to_string(), "user".to_string()]);
    }
    let target_id = actor_ids_by_name
        .iter()
        .find(|(name, _)| name == target)
        .map(|(_, id)| id.clone())?;
    Some(vec![speaker_id.to_string(), target_id])
}

pub(super) fn aside_thread_id(turn_index: usize, left_id: &str, right_id: &str) -> String {
    let (left, right) = if left_id <= right_id {
        (left_id, right_id)
    } else {
        (right_id, left_id)
    };
    format!("aside-{turn_index}-{left}-{right}")
}

pub(super) fn thread_id_for_reply(
    turn_index: usize,
    base_thread_id: &str,
    speaker_id: &str,
    aside_to: Option<&str>,
    actor_ids_by_name: &[(String, String)],
) -> String {
    let Some(target_id) = aside_to.and_then(|target| {
        actor_ids_by_name
            .iter()
            .find(|(name, _)| name == target)
            .map(|(_, id)| id.clone())
    }) else {
        return base_thread_id.to_string();
    };
    if target_id == speaker_id {
        return base_thread_id.to_string();
    }
    aside_thread_id(turn_index, speaker_id, &target_id)
}

/// 主循环结束后，如果最后两句是两个角色互相低声，就把这条侧对话
/// 再续一到两拍。只续同一对角色，且最多四句，避免变成无限私聊。
pub(super) fn active_private_thread(
    said: &[SaidLine],
    actor_ids_by_name: &[(String, String)],
) -> Option<PrivateThread> {
    let last = said.last()?;
    let thread_id = last.thread_id.clone()?;
    let target_id = actor_ids_by_name
        .iter()
        .find(|(name, _)| Some(name.as_str()) == last.aside_to.as_deref())
        .map(|(_, id)| id.clone())?;
    if target_id == last.speaker_id {
        return None;
    }
    let turns = said
        .iter()
        .filter(|line| line.thread_id.as_deref() == Some(thread_id.as_str()))
        .count();
    if turns >= MAX_THREAD_TURNS {
        return None;
    }
    // 如果上一句正是目标在回最后一句，下一拍轮到最初说话的人；
    // 否则这是侧对话的第一句，先让被低声叫住的人回应。
    let prev = said.get(said.len().saturating_sub(2));
    let alternating = said.len() >= 2
        && prev.is_some_and(|prev| {
            prev.speaker_id == target_id
                && prev.aside_to.as_deref() == Some(last.name.as_str())
                && prev.thread_id.as_deref() == Some(thread_id.as_str())
        });
    let next_id = if alternating {
        prev.map(|prev| prev.speaker_id.clone())
            .unwrap_or(target_id.clone())
    } else {
        target_id
    };
    let other_id = last.speaker_id.clone();
    let other_name = last.name.clone();
    let next_known = actor_ids_by_name.iter().any(|(_, id)| id == &next_id);
    let other_known = actor_ids_by_name.iter().any(|(_, id)| id == &other_id);
    if !next_known || !other_known {
        return None;
    }
    Some(PrivateThread {
        id: thread_id,
        next_id,
        other_id,
        other_name,
    })
}

/// 群像导演给演员排序时看到的额外上下文。字段都可缺省：没有上下文时
/// [`actor_priority`] 退回旧口径（点名 + 权重 + 上一句冷却 + 沉默加权）。
#[derive(Debug, Clone, Default)]
pub(crate) struct DirectorContext {
    /// 最近公开发言人，最新在前，最多 3 个；用于递减冷却。
    pub recent_speakers: Vec<String>,
    /// 聊天 header 里的角色认知，用于评估谁最该接“关于某人”的话头。
    pub beliefs: Vec<dimworld_domain::ActorBelief>,
    /// 演员这一拍的 beat 欲望 / 长期目标，用于和玩家话题做重合。
    pub wants: HashMap<String, String>,
    /// 玩家这一句明确点到的角色 id（被讨论者）；空表示没有特定对象。
    pub target_ids: Vec<String>,
}

/// 优先级拆解：每一项都能解释“为什么是他先说”。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct ActorPriorityBreakdown {
    pub total: i32,
    pub mentioned: i32,
    pub weight: i32,
    pub order: i32,
    pub recency: i32,
    pub silence: i32,
    /// 认识被讨论者：信任高会帮腔/靠近，敌意高会质疑/拆台，都更容易接话。
    pub relational: i32,
    /// 当前 beat 欲望 / 长期目标与玩家话题的重合度。
    pub goal: i32,
}

fn topic_bigrams(text: &str) -> std::collections::HashSet<String> {
    const STOP: &str =
        "的了在是和与也就都而及或把被让给对从向为以于之着过呢吧啊吗呀嘛么这那个些们他她它我你您里";
    let mut out = std::collections::HashSet::new();
    let mut prev: Option<char> = None;
    let mut word = String::new();
    let flush_word = |word: &mut String, out: &mut std::collections::HashSet<String>| {
        let trimmed = std::mem::take(word);
        if trimmed.chars().count() >= 3 {
            out.insert(trimmed);
        }
    };
    for ch in text.to_lowercase().chars() {
        if ('\u{4e00}'..='\u{9fff}').contains(&ch) {
            flush_word(&mut word, &mut out);
            if STOP.contains(ch) {
                prev = None;
            } else {
                if let Some(previous) = prev
                    && previous != ch
                {
                    out.insert(format!("{previous}{ch}"));
                }
                prev = Some(ch);
            }
        } else {
            prev = None;
            if ch.is_alphanumeric() {
                word.push(ch);
            } else {
                flush_word(&mut word, &mut out);
            }
        }
    }
    flush_word(&mut word, &mut out);
    out
}

/// 话题重合奖励：共享 1 个有效二元组 +6，封顶 +12。
fn goal_topic_bonus(user_input: &str, want: &str) -> i32 {
    if user_input.trim().chars().count() < 2 || want.trim().chars().count() < 2 {
        return 0;
    }
    let input = topic_bigrams(user_input);
    if input.is_empty() {
        return 0;
    }
    let goal = topic_bigrams(want);
    if goal.is_empty() {
        return 0;
    }
    let shared = input.intersection(&goal).count() as i32;
    (shared * 6).clamp(0, 12)
}

fn relational_bonus(id: &str, context: &DirectorContext) -> i32 {
    context
        .target_ids
        .iter()
        .filter(|target| target.as_str() != id)
        .filter_map(|target| {
            context
                .beliefs
                .iter()
                .find(|belief| {
                    belief.actor_id.trim() == id && belief.target_id.trim() == target.as_str()
                })
                .map(|belief| {
                    let trust = belief.trust.clamp(-100, 100).abs();
                    if trust > 20 {
                        ((trust - 20) / 10).clamp(1, 8)
                    } else {
                        0
                    }
                })
        })
        .max()
        .unwrap_or(0)
}

fn recency_penalty(id: &str, last_speaker: Option<&str>, context: Option<&DirectorContext>) -> i32 {
    if let Some(context) = context
        && let Some(position) = context
            .recent_speakers
            .iter()
            .position(|speaker| speaker == id)
    {
        // 最近一句 -180，上一句 -125，再上一句 -70；更早不惩罚。
        return -(180 - position as i32 * 55).max(0);
    }
    if last_speaker == Some(id) { -180 } else { 0 }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn actor_priority_breakdown(
    group: &Group,
    user_input: &str,
    id: &str,
    name: &str,
    order: usize,
    last_speaker: Option<&str>,
    silence_turns: i32,
    context: Option<&DirectorContext>,
) -> ActorPriorityBreakdown {
    let mentioned = user_input.contains(name)
        || user_input.contains(&format!("@{name}"))
        || user_input.contains(id)
        || context.is_some_and(|ctx| ctx.target_ids.iter().any(|target| target == id));
    let weight = group
        .member_config
        .get(id)
        .map(|config| config.weight)
        .unwrap_or(1) as i32;
    // 没点名时别让同一个人永远拿第一拍；上一轮刚说过的人降权，
    // 但点名仍然能把他拉回来。
    let recency = recency_penalty(id, last_speaker, context);
    // 久未开口的人要能被推进焦点簇和接话位，否则十轮里只有两三个人轮流说话。
    // 12 条公开消息封顶，避免一个很早以前的发言者永久霸占优先级。
    let silence = silence_turns.clamp(0, 12) * 15;
    let mentioned_score = if mentioned { 1000 } else { 0 };
    let weight_score = weight * 10;
    let order_score = -(order as i32);
    let relational = context.map(|ctx| relational_bonus(id, ctx)).unwrap_or(0);
    let goal = context
        .and_then(|ctx| ctx.wants.get(id))
        .map(|want| goal_topic_bonus(user_input, want))
        .unwrap_or(0);
    let total =
        mentioned_score + weight_score + order_score + recency + silence + relational + goal;
    ActorPriorityBreakdown {
        total,
        mentioned: mentioned_score,
        weight: weight_score,
        order: order_score,
        recency,
        silence,
        relational,
        goal,
    }
}

#[cfg(test)]
pub(super) fn actor_priority(
    group: &Group,
    user_input: &str,
    id: &str,
    name: &str,
    order: usize,
    last_speaker: Option<&str>,
    silence_turns: i32,
) -> i32 {
    actor_priority_breakdown(
        group,
        user_input,
        id,
        name,
        order,
        last_speaker,
        silence_turns,
        None,
    )
    .total
}

/// 最近 `max` 个不同的公开发言人（最新在前），用于递减冷却。
pub(super) fn recent_public_speakers(
    chat: &ChatFile,
    cast_ids: &[String],
    max: usize,
) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for message in chat.messages.iter().rev() {
        if message.is_user || message.is_system || message.is_hidden() || !message.is_visible_to("")
        {
            continue;
        }
        if let Some(speaker) = message.speaker_id()
            && cast_ids.iter().any(|id| id == speaker)
            && !seen.iter().any(|known| known == speaker)
        {
            seen.push(speaker.to_string());
            if seen.len() >= max {
                break;
            }
        }
    }
    seen
}

/// 每个在场角色距上一次公开发言隔了多少条公开消息；从未发言给 99。
/// 用于把“久未开口的人”推回焦点，而不是每轮都由最近两三个人占满。
pub(super) fn silence_turns_by_speaker(
    chat: &ChatFile,
    cast_ids: &[String],
) -> HashMap<String, i32> {
    let mut seen: HashMap<String, i32> = HashMap::new();
    let mut count = 0i32;
    for message in chat.messages.iter().rev() {
        if message.is_user || message.is_system || message.is_hidden() || !message.is_visible_to("")
        {
            continue;
        }
        if let Some(speaker) = message.speaker_id()
            && cast_ids.iter().any(|id| id == speaker)
            && !seen.contains_key(speaker)
        {
            seen.insert(speaker.to_string(), count);
        }
        count += 1;
    }
    cast_ids
        .iter()
        .map(|id| (id.clone(), seen.get(id).copied().unwrap_or(99)))
        .collect()
}

pub(super) fn last_public_speaker(chat: &ChatFile) -> Option<String> {
    chat.messages
        .iter()
        .rev()
        .find(|message| {
            !message.is_user
                && !message.is_system
                && !message.is_hidden()
                && message.is_visible_to("")
        })
        .and_then(ChatMessage::speaker_id)
        .map(str::to_owned)
}

pub(super) fn last_actor_used_action(chat: &ChatFile, speaker_id: &str) -> bool {
    chat.messages
        .iter()
        .rev()
        .find(|message| message.speaker_id() == Some(speaker_id))
        .map(|message| {
            let text = message.mes.trim_start();
            text.starts_with('（') || text.starts_with('(')
        })
        .unwrap_or(false)
}

pub(super) fn actor_voice_note(
    note: &str,
    chat: &ChatFile,
    speaker_id: &str,
    is_baton: bool,
    reaction_only: bool,
) -> String {
    let mut prefix = if last_actor_used_action(chat, speaker_id) {
        "你上一条已经用过括号动作；这一条直接说话，不要再写动作。".to_string()
    } else {
        "这条如果要写动作，最多一句；能直接说就直说。".to_string()
    };
    prefix.push_str(" 你是当前角色本人，不是旁白，也不是导演：只写自己的第一人称动作和台词，禁止写其他角色的动作、台词、心理或用“他/她”叙述别人。");
    if reaction_only {
        prefix.push_str(" 你这一轮是旁边接话的人：最多两句、60 字以内，要接住刚才的话头；可以是一个动作加半句话，不要写成整段回答。");
    } else if !is_baton {
        prefix.push_str(" 你是插话，最多两句。");
    }
    // 群聊主发言者也要守同一套人声规则：短句、少解释、别把潜台词说破。
    // 之前只有单聊有这套规则，群聊容易写成“这不合规矩，我知道不合规矩”
    // 这种自我解释。接话位不塞，避免 60 字预算被规则吃光。
    if !reaction_only {
        prefix.push_str("\n\n");
        prefix.push_str(performance::HUMAN_VOICE_RULES);
    }
    if let Some(repetition) = performance::actor_repetition_note(&chat.messages, speaker_id, 8) {
        prefix.push('\n');
        prefix.push_str(&repetition);
    }
    format!("{prefix}\n\n{note}")
}

pub(super) fn parse_actor_decision(raw: &str) -> ActorDecision {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ActorDecision::default();
    }
    if let Some(value) = parse_json_like(trimmed) {
        let text = value
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let speak = value
            .get("speak")
            .and_then(Value::as_bool)
            .unwrap_or(!text.is_empty());
        let reply_to = value
            .get("to")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|target| !target.is_empty())
            .map(ToOwned::to_owned);
        if !speak {
            return ActorDecision::default();
        }
        return ActorDecision {
            speak: true,
            text,
            delay_ms: value.get("delay_ms").and_then(Value::as_u64).unwrap_or(600),
            reply_to,
            aside: value.get("aside").and_then(Value::as_bool).unwrap_or(false),
            turn_type: value
                .get("turn_type")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned),
            move_to: value
                .get("move_to")
                .and_then(Value::as_str)
                .map(sanitize_move_to)
                .filter(|value| !value.is_empty() && value.chars().count() <= 24),
        };
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower == "[pass]"
        || lower == "pass"
        || lower.contains("[pass]")
        || lower.contains("\"speak\":false")
    {
        return ActorDecision::default();
    }
    // 模型偶尔会把 JSON 截断（预算或流式结束），serde 解析失败；
    // 这时不能把整段 `{"speak":true,"text":"...` 当成角色台词。
    // 复用流式提取器，至少保住已经写出来的正文。
    if let Some(text) = actor_stream_text(trimmed) {
        let text = text.trim().to_string();
        if !text.is_empty() {
            return ActorDecision {
                speak: true,
                text,
                delay_ms: 600,
                reply_to: None,
                aside: false,
                turn_type: None,
                move_to: None,
            };
        }
    }
    let text = trimmed
        .strip_prefix("[speak]")
        .unwrap_or(trimmed)
        .trim()
        .to_string();
    ActorDecision {
        speak: !text.is_empty(),
        text,
        delay_ms: 600,
        reply_to: None,
        aside: false,
        turn_type: None,
        move_to: None,
    }
}

pub(super) fn parse_json_like(text: &str) -> Option<Value> {
    let trimmed = text.trim();
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|rest| rest.trim_start())
        .map(|rest| rest.strip_suffix("```").unwrap_or(rest).trim())
        .unwrap_or(trimmed);
    if let Ok(value) = serde_json::from_str(unfenced) {
        return Some(value);
    }
    let start = unfenced.find('{')?;
    // 模型偶尔会先输出一条完整 JSON，又在后面补一句 `{"speak":false}`。
    // 这时不能把整段从第一个 `{` 截到最后一个 `}`，那样必然解析失败，
    // 随后又被字符串里的 `"speak":false` 误判成 pass。逐个闭合括号尝试，
    // 取第一个能独立解析的对象，保住已经流出去的正文。
    for (offset, _) in unfenced[start..].match_indices('}') {
        let end = start + offset + 1;
        if let Ok(value) = serde_json::from_str(&unfenced[start..end]) {
            return Some(value);
        }
    }
    None
}

/// 从还在增长的 actor JSON 里取出已经稳定的 `text` 字段前缀。
///
/// 演员的正文包在 `{"speak":true,"text":"..."}` 里，不能把原始 JSON 直接丢给
/// 前端；但只在 `actor_done` 时一次性显示，用户会先盯着“思考过程”等很久。
/// 这里在流式内容里找到 text 字段，按 JSON 字符串规则解码已经完整的部分，
/// 让正文可以边生成边出现。遇到尚未收完的转义（如半个 `\uXXXX`）就停在
/// 前一个安全字符，下一块内容到达时从整段重新解码，因此不会吐出半截转义。
pub(super) fn actor_stream_text(raw: &str) -> Option<String> {
    let key_at = raw.find("\"text\"")?;
    let rest = raw[key_at + "\"text\"".len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => break,
            '\\' => {
                let Some(esc) = chars.next() else { break };
                match esc {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'b' => out.push('\u{0008}'),
                    'f' => out.push('\u{000C}'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' => {
                        let mut code = String::with_capacity(4);
                        for _ in 0..4 {
                            match chars.next() {
                                Some(c) => code.push(c),
                                None => break,
                            }
                        }
                        if code.len() < 4 {
                            break;
                        }
                        let Ok(value) = u16::from_str_radix(&code, 16) else {
                            break;
                        };
                        // 代理对：emoji 之类的字符可能被序列化成两个 \uXXXX。
                        if (0xD800..=0xDBFF).contains(&value) {
                            let (Some('\\'), Some('u')) = (chars.next(), chars.next()) else {
                                break;
                            };
                            let mut low = String::with_capacity(4);
                            for _ in 0..4 {
                                match chars.next() {
                                    Some(c) => low.push(c),
                                    None => break,
                                }
                            }
                            if low.len() < 4 {
                                break;
                            }
                            let Ok(low) = u16::from_str_radix(&low, 16) else {
                                break;
                            };
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                break;
                            }
                            let code = 0x10000
                                + (((value as u32) - 0xD800) << 10)
                                + ((low as u32) - 0xDC00);
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            } else {
                                break;
                            }
                        } else if let Some(ch) = char::from_u32(value as u32) {
                            out.push(ch);
                        } else {
                            break;
                        }
                    }
                    _ => break,
                }
            }
            _ => out.push(ch),
        }
    }
    Some(out)
}

/// 流式 JSON 里一旦出现 `"speak":false`，就不要再把后面的 `text` 当正文
/// 推给前端。否则模型先说了一句又决定 pass，前端会先看到一行字，最后
/// 收到 actor_pass 把整行删掉，像角色说到一半凭空消失。
pub(super) fn actor_stream_speaking(raw: &str) -> Option<bool> {
    let key_at = raw.find("\"speak\"")?;
    let rest = raw[key_at + "\"speak\"".len()..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

/// 解析失败或 JSON 被预算截断时，保留流式已经完整吐出的正文；
/// 只有“最终文本确实是流式文本的前缀”才回退，避免把改口草稿当成定稿。
pub(super) fn prefer_streamed_text(saved: &str, streamed: &str) -> String {
    if !streamed.trim().is_empty()
        && saved.chars().count() < streamed.chars().count()
        && streamed.starts_with(saved)
    {
        return streamed.to_string();
    }
    saved.to_string()
}

pub(super) fn is_transient_actor_error(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    [
        "502",
        "429",
        "econnreset",
        "connection",
        "超时",
        "timed out",
        "temporarily",
    ]
    .iter()
    .any(|needle| error.contains(needle))
}

pub(super) fn remember_partial(partial: Option<&Arc<Mutex<String>>>, text: &str) {
    if let Some(partial) = partial
        && let Ok(mut slot) = partial.lock()
    {
        *slot = text.to_string();
    }
}

/// 演员的 `move_to` 只该是地点名，不该带“检查阀门”“找福斯”“守着”这类动作。
/// 模型经常把“我到了锅炉房检查阀门”整句塞进来；不清理会让同一个地点在
/// `actor_locations` 里裂成“锅炉房”和“锅炉房检查阀门”两个场景。
pub(crate) fn sanitize_move_to(raw: &str) -> String {
    let mut text = raw
        .trim()
        .trim_matches(|ch: char| {
            ch.is_whitespace()
                || matches!(
                    ch,
                    '“' | '”'
                        | '"'
                        | '\''
                        | '「'
                        | '」'
                        | '，'
                        | ','
                        | '。'
                        | '；'
                        | ';'
                        | '：'
                        | ':'
                )
        })
        .to_string();
    // 先掐掉地点后面的从句/补充说明。
    if let Some(pos) = text
        .char_indices()
        .find(|(_, ch)| {
            matches!(
                ch,
                '，' | ',' | '。' | '；' | ';' | '：' | ':' | '（' | '(' | '—' | '…'
            )
        })
        .map(|(pos, _)| pos)
    {
        text = text[..pos].trim().to_string();
    }
    // 再掐掉地点后的动作。只在动作词不位于开头时截断，
    // 避免把“检修口”这种本身带动词的地点名砍没。
    const ACTIONS: &[&str] = &[
        "检查", "查看", "巡查", "巡视", "搜查", "搜索", "寻找", "调查", "探查", "查", "找", "守着",
        "守", "盯着", "盯", "等着", "等", "看看",
    ];
    let mut cut = text.chars().count();
    for action in ACTIONS {
        if let Some(pos) = text.find(action) {
            let before = text[..pos].chars().count();
            if before >= 2 {
                cut = cut.min(text[..pos].trim_end().chars().count());
            }
        }
    }
    if cut < text.chars().count() {
        text = text.chars().take(cut).collect::<String>();
    }
    text.trim().to_string()
}
