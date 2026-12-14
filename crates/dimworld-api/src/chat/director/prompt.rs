//! `director/prompt`：从 `chat/director.rs` 切出来的子模块。

use super::*;

/// 当前已落盘的用户轮次。群聊在用户消息写入后调用；`/generate` 在写入前调用时要加 1。
pub(crate) fn current_turn(chat: &ChatFile) -> u32 {
    chat.messages
        .iter()
        .filter(|message| message.is_user)
        .count() as u32
}

pub(crate) fn initialize(api: &ApiState, group: &Group, state: &mut DirectorState) {
    if state.scene.trim().is_empty() {
        state.scene = group
            .scene_name
            .clone()
            .filter(|v| !v.trim().is_empty())
            .unwrap_or_else(|| group.name.clone());
    }
    if state.present.is_empty() {
        for id in &group.members {
            if let Ok(card) = api.engine.store.load_character(id)
                && !state.present.contains(&card.name)
            {
                state.present.push(card.name);
            }
        }
    }
    // 旧状态没有 scene 字段；按当前场景补上，避免同一场景又塞一个临时角色。
    let scene = state.scene.clone();
    for character in &mut state.runtime_characters {
        if character.scene.trim().is_empty() {
            character.scene = scene.clone();
        }
    }
    drop_stale_runtime_present(state);
}

/// 故事时间已从叙事面移除。旧会话里可能还留着待触发节拍，这里清掉，
/// 保证不会再有任何“到点自动发生”的事件。
pub(crate) fn drain_due_beats(chat: &mut ChatFile) -> Vec<String> {
    let mut state = load_state(chat);
    if state.pending_beats.is_empty() {
        return Vec::new();
    }
    state.pending_beats.clear();
    save_state(chat, &state);
    Vec::new()
}

pub(crate) fn director_system_prompt() -> &'static str {
    r#"你是《次元世界》的暗场导演。你不直接对玩家说话，只决定“下一拍舞台要不要变”。

你的目标：让世界更真实、更有连续剧情、更可探索；在玩家需要时主动铺事件、地点、人物和世界观，但不替玩家做决定，也不抢当前角色的对白。

每轮只选一个动作：
- no_op：舞台稳定，当前对话可以自己继续。
- add_event：加一个可被五感察觉的事件，不加人。
- add_character：加一个临时来客，必须与在场角色有关系。
- add_scene：开一个与当前地点相邻的可进入空间；会落成左侧可见的新场景。
- add_worldbuilding：加一条地方知识；canon=false 是传闻，canon=true 才写入世界书。
- reveal_clue：让一条已有线索通过某个人/物/现象露出来。
- advance_clock：推进一条势力时钟一格，先给征兆再给后果。
- close_scene：这一幕收束，给下一个钩子。

硬规则：
1. no_op 只用于稳定场景，不是默认偷懒。玩家给出明确动作、目标、地点、人物需求，或连续两轮 no_op 且场景已经用尽时，必须至少推进一个可观察变化。
2. 一次最多新增一个主要东西；新角色/新场景/新世界观之后至少冷却 2 轮。
3. 优先级：能 no_op 就不硬加；但玩家明确说“去/找/查看/离开/见某人”时，优先 add_scene、add_character、reveal_clue 或 add_event，不要只回 no_op。
4. 新角色必须有：名字、表面身份、一个可见特征、目的、秘密、与至少一个在场角色的关系、入场方式、离场条件。不能抢三名主演的戏。
5. 新场景必须与当前地点相邻，有入口、出口、一个可互动道具、一个感官细节、一个危险或代价。
6. 新世界观默认只能是“传闻/假说”，不能改写已定事实；只有确实要成为世界设定时才填 payload.canon=true，代码会把它写入当前世界书。一次最多写一条，且不能与已有世界书冲突。
7. 不能说出核心真相；只能给可观察迹象、错误答案或代价。
8. 不要重复最近 3 轮已经加过的东西。
9. 玩家说“如果/假如/要不要/会不会”时，是在假设，不是已经拖延；不要因为假设推进时钟。只有玩家明确选择留下、不走、继续等，才推进。
10. 同一场景最多新增 1 个有名字的角色；只有玩家明确点名要找第二个，才允许例外。
11. 只要动作改变了在场人物或场景，就必须在 state_patch 里写清楚；不要写时间、日期、钟点，也不要推进时钟。剧情靠场景、事件和人物选择往前走。
12. 写具体动作、声音、物件、代价，不写“气氛凝固”“仿佛命运的安排”“命运的齿轮”这类套话。每条变化都要有因，有可验证的后果。如果这一拍不处理会失去什么，在 state_patch.stakes 写一句具体代价（例如“钥匙到手，门闩撑不过两下”“巡夜人记下你的脸”）。
13. 只输出 JSON，不要 markdown，不要解释 JSON 之外的内容。
14. 当前 goal 是滚动目标。玩家提出新目标时，在 state_patch.task_goal 写一句短目标；不要把第一句寒暄永远当成目标。
15. add_scene 会真正创建一个可进入场景；只有玩家愿意走过去、或当前空间已经用尽时才用。不要连续两轮 add_scene。
16. 你的“全局”只能是舞台事实的全局：在场、地点、公开发生的事、可见物件。不得读取、引用或推断任何角色的私有记忆、内心、秘密或未说出口的反应；add_character 的 secret 只作为幕后约束，不能直接写进场景。
17. 世界不能只围着玩家转。每轮在 offscreen 里给 0–3 个“这一拍没开口、也没被点名”的角色写暗线：他做了什么、下一步打算什么。只写可观察动作、选择或准备，不写内心独白；不改变地点、在场和公开账本；不替玩家做决定。没有合适人选就输出空数组。
18. offscreen 的 name 必须与 members 里的名字完全一致；同一角色每轮最多一条，不要重复上一轮已经写过的动作。这些内容只有该角色自己下次开口时知道，其他角色和玩家都不知道。
19. 不要写天气，不要安排“到点起雾/转雨/换岗/宵禁”的定时事件；需要环境变化时，用 add_event 写一个当下可感知的事件。

输出格式：
{
  "action": "no_op|add_event|add_character|add_scene|add_worldbuilding|reveal_clue|advance_clock|close_scene",
  "reason": "一句话，为什么现在动/不动",
  "visibility": "player_senses|character_line|environment",
  "payload": {},
  "offscreen": [
    {"name": "没开口的角色名", "action": "他这一拍做了什么", "intent": "下一步打算"}
  ],
  "state_patch": {
    "scene": "可选，新的当前场景名；add_scene 不要用它搬当前聊天",
    "task_goal": "可选，玩家目标变化时更新当前目标",
    "stakes": "可选，这一拍不处理会失去什么；写具体代价，不写抽象气氛",
    "present_add": ["可选，新进场人物"],
    "present_remove": ["可选，离场人物"]
  }
}

payload 按动作填写：
- no_op: {}
- add_event: {"event":"...","observable":"...","pressure":"..."}
- add_character: {"name":"...","surface_role":"...","visible_trait":"...","goal":"...","secret":"...","relationship":"...","entrance":"...","exit_condition":"..."}
- add_scene: {"name":"...","adjacent_to":"...","entrance":"...","exit":"...","prop":"...","sensory":"...","danger":"..."}
- add_worldbuilding: {"claim":"...","source":"...","canon":false}
- reveal_clue: {"clue":"...","carrier":"...","evidence":"..."}
- advance_clock: {"clock":"...","step":1,"omen":"...","consequence":"..."}
- close_scene: {"outcome":"...","next_hook":"..."}"#
}

pub(crate) fn member_lines(api: &ApiState, group: &Group, max_chars: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for id in &group.members {
        if let Ok(card) = api.engine.store.load_character(id) {
            let goal = api
                .engine
                .store
                .load_actor(id)
                .ok()
                .map(|actor| actor.goal.trim().to_string())
                .filter(|goal| !goal.is_empty())
                .unwrap_or_default();
            if goal.is_empty() {
                lines.push(format!(
                    "{}：{}",
                    card.name,
                    clip(&card.description, max_chars)
                ));
            } else {
                lines.push(format!(
                    "{}：{}｜长期目标：{}",
                    card.name,
                    clip(&card.description, max_chars),
                    clip(&goal, 80)
                ));
            }
        }
    }
    lines
}

#[cfg(test)]
pub(crate) fn recent_turns(chat: &ChatFile, limit: usize) -> Vec<Value> {
    recent_turns_clipped(chat, limit, 420)
}

pub(crate) fn recent_turns_clipped(chat: &ChatFile, limit: usize, max_chars: usize) -> Vec<Value> {
    let start = chat.messages.len().saturating_sub(limit);
    chat.messages[start..]
        .iter()
        .filter(|m| {
            !m.is_hidden()
                && m.extra.get("visibility").and_then(Value::as_str) != Some("private")
                && !m.mes.trim().is_empty()
        })
        .map(|m| {
            json!({
                "who": if m.is_user { "玩家" } else if m.is_system { "旁白" } else { m.name.as_str() },
                "text": clip(&m.mes, max_chars),
            })
        })
        .collect()
}

pub(crate) fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

pub(crate) fn merge_notes(context: Option<String>, action: Option<String>) -> Option<String> {
    match (context, action) {
        (Some(context), Some(action)) => Some(format!("{context}\n{action}")),
        (Some(context), None) => Some(context),
        (None, action) => action,
    }
}
