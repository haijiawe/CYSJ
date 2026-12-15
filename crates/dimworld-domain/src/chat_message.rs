// 从 lib.rs 拆出：聊天消息、楼层事件与场景时钟。
// 类型与函数原样搬移，use super::* 继承 crate 根的导入，对外路径不变。

use super::*;

/// 一条聊天消息。字段与聊天 `.jsonl` 的行一一对应。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ChatMessage {
    /// 消息 id。旧 `.jsonl` 没有这一列，读出来是空串；取的时候用
    /// [`ChatMessage::resolve_id`] 按位置兜底成 `idx-<下标>`，不会因为缺列报错。
    /// 一旦落盘过一次就会补上真实 id，此后下标变了 id 也不变。
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub name: String,
    pub is_user: bool,
    pub is_system: bool,
    pub send_date: Value,
    pub mes: String,
    pub extra: Value,
    pub swipes: Vec<String>,
    pub swipe_id: usize,
    pub swipe_info: Vec<Value>,
}

impl ChatMessage {
    pub fn new_id() -> String {
        uuid::Uuid::new_v4().to_string()
    }

    /// 缺 id 时补一个；返回是否真的补了（调用方据此决定要不要重写文件）。
    pub fn ensure_id(&mut self) -> bool {
        if !self.id.trim().is_empty() {
            return false;
        }
        self.id = Self::new_id();
        true
    }

    /// 对外用的 id：有 id 用 id，旧数据退化成 `idx-<下标>`。
    pub fn resolve_id(&self, index: usize) -> String {
        if self.id.trim().is_empty() {
            format!("idx-{index}")
        } else {
            self.id.clone()
        }
    }

    /// 这条消息是不是 `raw` 指的那条。`raw` 既可以是真 id，也可以是旧数据的
    /// `idx-<下标>` 兜底形式。
    pub fn matches_id(&self, raw: &str, index: usize) -> bool {
        let raw = raw.trim();
        if raw.is_empty() {
            return false;
        }
        if !self.id.trim().is_empty() {
            return self.id == raw;
        }
        raw == format!("idx-{index}")
    }

    pub fn user(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: Self::new_id(),
            name: name.into(),
            is_user: true,
            mes: text.into(),
            ..Default::default()
        }
    }

    pub fn assistant(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: Self::new_id(),
            name: name.into(),
            mes: text.into(),
            ..Default::default()
        }
    }

    /// `/sys` 或旁白：显示在聊天里，并以 system 角色进入后续上下文。
    pub fn system(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: Self::new_id(),
            name: name.into(),
            is_system: true,
            mes: text.into(),
            ..Default::default()
        }
    }

    /// 隐藏消息：仍保留在聊天文件里，但不再进入 prompt，也不显示正文。
    pub fn is_hidden(&self) -> bool {
        self.extra
            .get("dimworld_hidden")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub fn set_hidden(&mut self, hidden: bool) {
        if !self.extra.is_object() {
            self.extra = serde_json::json!({});
        }
        if let Some(obj) = self.extra.as_object_mut() {
            if hidden {
                obj.insert("dimworld_hidden".into(), Value::Bool(true));
            } else {
                obj.remove("dimworld_hidden");
            }
        }
    }

    /// 模型返回的推理文本；为空时不显示。
    pub fn reasoning(&self) -> Option<&str> {
        self.extra
            .get("dimworld_reasoning")
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
    }

    pub fn set_reasoning(&mut self, reasoning: impl Into<String>) {
        let reasoning = reasoning.into();
        if !self.extra.is_object() {
            self.extra = serde_json::json!({});
        }
        if let Some(obj) = self.extra.as_object_mut() {
            if reasoning.trim().is_empty() {
                obj.remove("dimworld_reasoning");
            } else {
                obj.insert("dimworld_reasoning".into(), Value::String(reasoning));
            }
        }
    }

    /// 当前选中 swipe 的文本；没有 swipe 时退回 `mes`。
    pub fn active_text(&self) -> &str {
        self.swipes
            .get(self.swipe_id)
            .map(String::as_str)
            .unwrap_or(&self.mes)
    }

    /// 改写当前选中 swipe 的文本；没有 swipe 时写 `mes`。与 `active_text` 同一口径。
    pub fn set_active_text(&mut self, text: String) {
        match self.swipes.get_mut(self.swipe_id) {
            Some(swipe) => *swipe = text,
            None => self.mes = text,
        }
    }

    /// 服务端把本轮表情写进消息，前端优先读这个字段，读不到才走关键词推断。
    pub fn set_emotion(&mut self, emotion: &str) {
        if !EXPRESSION_EMOTIONS.contains(&emotion) {
            return;
        }
        if !self.extra.is_object() {
            self.extra = serde_json::json!({});
        }
        if let Some(obj) = self.extra.as_object_mut() {
            obj.insert(
                "dimworld_emotion".into(),
                Value::String(emotion.to_string()),
            );
        }
    }

    pub fn emotion(&self) -> Option<&str> {
        self.extra
            .get("dimworld_emotion")
            .and_then(Value::as_str)
            .filter(|emotion| EXPRESSION_EMOTIONS.contains(emotion))
    }

    pub fn set_emotion_from_text(&mut self) {
        let emotion = infer_emotion(self.active_text());
        self.set_emotion(emotion);
    }

    /// 群聊里记录稳定的角色 id，避免角色改名后记忆归错人。
    pub fn set_speaker_id(&mut self, speaker_id: &str) {
        if !self.extra.is_object() {
            self.extra = serde_json::json!({});
        }
        if let Some(obj) = self.extra.as_object_mut() {
            obj.insert("speaker_id".into(), Value::String(speaker_id.to_string()));
        }
    }

    pub fn speaker_id(&self) -> Option<&str> {
        self.extra.get("speaker_id").and_then(Value::as_str)
    }

    /// 群聊消息可见性。`public` 对所有成员可见；`private` 只对 `visible_to` 里的角色可见。
    pub fn set_visibility(&mut self, private: bool, visible_to: &[String]) {
        if !self.extra.is_object() {
            self.extra = serde_json::json!({});
        }
        if let Some(obj) = self.extra.as_object_mut() {
            obj.insert(
                "visibility".into(),
                Value::String(if private { "private" } else { "public" }.into()),
            );
            if private {
                obj.insert(
                    "visible_to".into(),
                    Value::Array(
                        visible_to
                            .iter()
                            .map(|id| Value::String(id.clone()))
                            .collect(),
                    ),
                );
            } else {
                obj.remove("visible_to");
            }
        }
    }

    /// 当前群成员能不能看到这条消息。旧消息没有可见性字段，按公开处理。
    pub fn is_visible_to(&self, actor_id: &str) -> bool {
        if self
            .extra
            .get("visibility")
            .and_then(Value::as_str)
            .is_none_or(|v| v == "public")
        {
            return true;
        }
        self.extra
            .get("visible_to")
            .and_then(Value::as_array)
            .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(actor_id)))
    }
}

/// 一轮群聊的发言记录：谁开口、谁让话。存在 header 里，不混进聊天正文。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
pub struct FloorEvent {
    pub turn: usize,
    pub baton: String,
    pub spoke: Vec<String>,
    pub passed: Vec<String>,
}

/// 地点别名：模型常把“大钟楼齿轮室”缩成“齿轮室”。只要一个是另一个的
/// 子串，就按同一地点处理，避免回到旧地点时被误判成新地点。
/// “门口/入口/里/外”这类方向后缀不构成新地点：玩家说“退到齿轮室门口”
/// 时仍在同一间屋子的视野里，不能因此把原本在场的人全部踢出主镜头。
pub fn same_place(left: &str, right: &str) -> bool {
    fn place_core(place: &str) -> &str {
        let mut core = place.trim();
        for suffix in [
            "门口", "门外", "门内", "入口", "出口", "里面", "外面", "外", "内", "里",
        ] {
            if let Some(stripped) = core.strip_suffix(suffix) {
                let stripped = stripped.trim();
                if stripped.chars().count() >= 2 {
                    core = stripped;
                    break;
                }
            }
        }
        core
    }

    let left = place_core(left);
    let right = place_core(right);
    if left.is_empty() || right.is_empty() {
        return false;
    }
    if left == right {
        return true;
    }
    let (shorter, longer) = if left.chars().count() <= right.chars().count() {
        (left, right)
    } else {
        (right, left)
    };
    shorter.chars().count() >= 2 && longer.contains(shorter)
}

/// 当前场景的可编辑快照。存在 chat header 里，跟着分支/导出一起走。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct SceneState {
    /// 故事内天数，可带小数；`None` 表示还没定。
    pub day: Option<f64>,
    pub time_of_day: String,
    /// 当前天气，短句（“细雨”“起了白雾”）。由导演或节拍改，代码只负责
    /// 保存和渲染，不做自动气象模拟——天气是叙事，不是随机数。
    pub weather: String,
    /// 按地点记住的天气。键是地点，值是那里的天气短句；换到某地时恢复
    /// 当地天气，让“山里下雪、城里晴”成立。`weather` 始终是当前地点的
    /// 镜像，渲染和提示词只读 `weather`。
    pub location_weather: BTreeMap<String, String>,
    pub location: String,
    /// 在场角色 id；群聊里用来对照导演 present。
    pub present: Vec<String>,
    /// 分头行动时每个角色自己的地点；键是 actor id。没有条目的角色
    /// 跟随 `location`。空表表示全员在同一场景，兼容旧数据。
    pub actor_locations: BTreeMap<String, String>,
    pub recent_events: Vec<String>,
    pub notes: String,
    /// 按地点拆开的记忆摘要。键是地点，值只包含该地点的人能看见/听见的事；
    /// 不能塞进全局 `memory_summary`，否则离场角色会从摘要里偷看到玩家那边。
    pub location_summaries: BTreeMap<String, String>,
    /// 每个地点已经压缩到第几条本地可见消息，用来避免重复摘要。
    pub location_summary_counts: BTreeMap<String, usize>,
    /// 与本场状态绑定的场景图；由服务端生成或后台写入，不参与提示词。
    pub image_url: Option<String>,
    /// 故事时钟：从第 1 天 00:00 起算的分钟数。`0` 表示还没建立，
    /// 首次推进时从 `day` + `time_of_day` 的文字推算一次。
    ///
    /// 单独存分钟而不是只靠 `day: f64`，是因为“第 3 天 傍晚”到“第 3 天 深夜”
    /// 用小数天表示会变成 3.6、3.9 这种读起来不像人话的数字；时钟以分钟为准，
    /// `day` 只保留整数天，时段仍写自然语言。
    pub clock_minutes: u64,
    pub updated_at_ms: u64,
}

/// 推进故事时钟的结果。只带可读标签和跨度，方便直接写进回响或前端提示。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClockShift {
    pub from_minutes: u64,
    pub to_minutes: u64,
    /// 本次推进的分钟数。
    pub minutes: u32,
    /// 跨过了几个午夜。
    pub crossed_days: u64,
    pub from_label: String,
    pub to_label: String,
}

/// 把自然语言时段折成分钟偏移。认不出来时按上午 9 点算，
/// 因为“没写时间”通常是作者懒得写，而不是深夜。
fn period_minutes(text: &str) -> u64 {
    let text = text.trim();
    if text.is_empty() {
        return 9 * 60;
    }
    const TABLE: &[(&[&str], u64)] = &[
        (&["深夜", "午夜", "子夜", "凌晨三", "三更"], 23 * 60),
        (&["凌晨", "破晓前", "四更", "五更"], 4 * 60),
        (&["黎明", "清晨", "早晨", "早上", "日出", "拂晓"], 6 * 60),
        (&["上午", "辰时", "巳时"], 9 * 60),
        (&["正午", "中午", "午时", "晌午"], 12 * 60),
        (&["午后", "下午", "未时", "申时"], 14 * 60),
        (&["黄昏", "傍晚", "日落", "酉时", "薄暮"], 18 * 60),
        (
            &["夜晚", "夜里", "入夜", "晚上", "戌时", "亥时", "夜"],
            20 * 60,
        ),
    ];
    for (words, minutes) in TABLE {
        if words.iter().any(|word| text.contains(word)) {
            return *minutes;
        }
    }
    9 * 60
}

/// 分钟偏移 → 自然语言时段。边界按叙事习惯切，不按钟表整点切。
fn period_label(minute_of_day: u64) -> &'static str {
    match minute_of_day % 1440 {
        0..=239 => "深夜",
        240..=359 => "凌晨",
        360..=539 => "清晨",
        540..=659 => "上午",
        660..=779 => "正午",
        780..=1019 => "午后",
        1020..=1139 => "黄昏",
        1140..=1319 => "夜晚",
        _ => "深夜",
    }
}

/// “第 3 天 傍晚 18:40”；整点不写分钟，读起来更像小说。
pub fn clock_label(minutes: u64) -> String {
    let day = minutes / 1440 + 1;
    let minute_of_day = minutes % 1440;
    let hour = minute_of_day / 60;
    let minute = minute_of_day % 60;
    let period = period_label(minute_of_day);
    if minute == 0 {
        format!("第 {day} 天 {period} {hour}:00")
    } else {
        format!("第 {day} 天 {period} {hour}:{minute:02}")
    }
}

/// “18:40”，只取钟点。
pub fn clock_hhmm(minutes: u64) -> String {
    let minute_of_day = minutes % 1440;
    format!("{:02}:{:02}", minute_of_day / 60, minute_of_day % 60)
}

impl SceneState {
    /// 某个角色此刻的位置；没有单独记录时跟随全局地点。
    pub fn actor_location(&self, actor_id: &str) -> &str {
        self.actor_locations
            .get(actor_id)
            .map(String::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| self.location.trim())
    }

    /// 某个地点的本地摘要；地点别名按 `same_place` 归一。
    pub fn location_summary(&self, location: &str) -> Option<&str> {
        let location = location.trim();
        self.location_summaries
            .iter()
            .find(|(known, _)| same_place(known, location))
            .map(|(_, summary)| summary.trim())
            .filter(|summary| !summary.is_empty())
    }

    /// 写回某个地点的本地摘要，并记录该摘要覆盖到第几条本地消息。
    pub fn set_location_summary(&mut self, location: &str, summary: &str, covered: usize) {
        let location = location.trim();
        let summary = summary.trim();
        if location.is_empty() || summary.is_empty() {
            return;
        }
        let key = self
            .location_summaries
            .keys()
            .find(|known| same_place(known, location))
            .cloned()
            .unwrap_or_else(|| location.to_string());
        self.location_summaries
            .insert(key.clone(), summary.to_string());
        self.location_summary_counts.insert(key, covered);
    }

    pub fn location_summary_count(&self, location: &str) -> usize {
        self.location_summary_counts
            .iter()
            .find(|(known, _)| same_place(known, location))
            .map(|(_, count)| *count)
            .unwrap_or(0)
    }

    /// 某个地点记住的天气；地点别名按 `same_place` 归一。
    pub fn weather_at(&self, location: &str) -> Option<&str> {
        let location = location.trim();
        if location.is_empty() {
            return None;
        }
        self.location_weather
            .iter()
            .find(|(known, _)| same_place(known, location))
            .map(|(_, weather)| weather.trim())
            .filter(|weather| !weather.is_empty())
    }

    /// 把天气记到某个地点。地点为空时只改当前镜像，不进表。
    /// 地点就是当前场景时，`weather` 同步成同一个值。
    pub fn set_weather_at(&mut self, location: &str, weather: &str) {
        let weather = weather.trim();
        if weather.is_empty() {
            return;
        }
        let location = location.trim();
        if location.is_empty() {
            self.weather = weather.to_string();
            return;
        }
        let key = self
            .location_weather
            .keys()
            .find(|known| same_place(known, location))
            .cloned()
            .unwrap_or_else(|| location.to_string());
        self.location_weather.insert(key, weather.to_string());
        if self.location.trim().is_empty() || same_place(location, &self.location) {
            self.weather = weather.to_string();
        }
    }

    /// 清掉某个地点记住的天气；地点是当前场景时同时清空 `weather`。
    /// 不传地点（空串）只清当前镜像，历史地点保留。
    pub fn clear_weather_at(&mut self, location: &str) {
        let location = location.trim();
        if !location.is_empty() {
            self.location_weather
                .retain(|known, _| !same_place(known, location));
        }
        if location.is_empty()
            || self.location.trim().is_empty()
            || same_place(location, &self.location)
        {
            self.weather.clear();
        }
    }

    /// 换地点后把当前天气切换成新地点记住的那一份；新地点没有记录时，
    /// 把现在的天气记到新地点，表示同一片天继续罩着这里。
    pub fn adopt_location_weather(&mut self) {
        let location = self.location.trim().to_string();
        if location.is_empty() {
            return;
        }
        match self.weather_at(&location).map(str::to_string) {
            Some(weather) if !weather.is_empty() => self.weather = weather,
            _ => {
                let current = self.weather.trim().to_string();
                if !current.is_empty() {
                    self.set_weather_at(&location, &current);
                }
            }
        }
    }

    /// 把某个角色钉在指定地点；空地点不写，避免把“不知道”写成场景。
    pub fn pin_actor(&mut self, actor_id: &str, location: &str) {
        let actor_id = actor_id.trim();
        let location = location.trim();
        if actor_id.is_empty() || location.is_empty() {
            return;
        }
        self.actor_locations
            .insert(actor_id.to_string(), location.to_string());
        // `present` 是玩家当前镜头里的名单，不是“全群成员”。角色被钉到
        // 别处时必须同步移出，否则玩家这一拍的消息会带上所有离场角色，
        // 分线角色也会被误判成“在场”。主地点为空时保留旧行为。
        if self.location.trim().is_empty() || same_place(location, &self.location) {
            if !self.present.iter().any(|id| id == actor_id) {
                self.present.push(actor_id.to_string());
            }
        } else {
            self.present.retain(|id| id != actor_id);
        }
    }

    /// 校正旧数据或分线后的 `present`：只保留仍和玩家在同一地点的人。
    /// 没有 `actor_locations` 的旧会话不做处理，避免把全员误删。
    pub fn normalize_present(&mut self) {
        if self.location.trim().is_empty() || self.actor_locations.is_empty() {
            return;
        }
        let main = self.location.trim().to_string();
        self.present.retain(|id| {
            self.actor_locations
                .get(id)
                .map(|location| location.trim().is_empty() || same_place(location, &main))
                .unwrap_or(true)
        });
    }

    pub fn is_empty(&self) -> bool {
        // 时间与天气已从叙事面移除：它们即使残留在旧数据里，
        // 也不该让一个场景看起来“有内容”。
        self.location.trim().is_empty()
            && self.present.is_empty()
            && self.actor_locations.is_empty()
            && self.location_summaries.is_empty()
            && self.location_summary_counts.is_empty()
            && self
                .recent_events
                .iter()
                .all(|event| event.trim().is_empty())
            && self.notes.trim().is_empty()
    }

    /// 故事时钟的当前分钟数；旧数据按 `day` + 时段文字推算，不改状态。
    pub fn story_clock(&self) -> u64 {
        if self.clock_minutes > 0 {
            return self.clock_minutes;
        }
        let day = self.day.filter(|day| *day >= 1.0).unwrap_or(1.0);
        let day_offset = ((day - 1.0) * 1440.0).round().max(0.0) as u64;
        let minutes = day_offset + period_minutes(&self.time_of_day);
        // 完全没有时间线索时给一个像样的开场时刻，而不是午夜零点。
        if minutes == 0 { 8 * 60 } else { minutes }
    }

    /// 直接设定故事时钟，并把 `day` / `time_of_day` 同步成可读形式。
    pub fn set_story_clock(&mut self, minutes: u64) {
        let minutes = if minutes == 0 { 8 * 60 } else { minutes };
        self.clock_minutes = minutes;
        let day = minutes / 1440 + 1;
        self.day = Some(day as f64);
        self.time_of_day = period_label(minutes % 1440).to_string();
    }

    /// 推进故事时钟，返回推进前后的可读标签。跨天时 `day` 跟着涨。
    pub fn advance_story_clock(&mut self, minutes: u32) -> ClockShift {
        let from = self.story_clock();
        let to = from.saturating_add(minutes as u64);
        self.set_story_clock(to);
        ClockShift {
            from_minutes: from,
            to_minutes: to,
            minutes,
            crossed_days: (to / 1440).saturating_sub(from / 1440),
            from_label: clock_label(from),
            to_label: clock_label(to),
        }
    }

    /// “第 3 天 傍晚 18:40”这种给人和模型看的时间标签。
    pub fn story_time_label(&self) -> String {
        clock_label(self.story_clock())
    }

    /// 生成时注入系统提示词的紧凑文本。只保留地点、在场、最近事件和备注。
    ///
    /// 故事时间和天气已经从叙事面移除：字段仍保留用于兼容旧会话，
    /// 但不再渲染、不再影响生成。
    pub fn render(&self) -> String {
        self.render_story()
    }

    /// 兼容旧调用。时间开关不再改变渲染结果，保留参数只为不破坏调用方。
    pub fn render_with_time(&self, _with_time: bool) -> String {
        self.render_story()
    }

    fn render_story(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut lines = Vec::new();
        if !self.location.trim().is_empty() {
            lines.push(format!("地点：{}", self.location.trim()));
        }
        if !self.present.is_empty() {
            lines.push(format!("在场：{}", self.present.join("、")));
        }
        let events = self
            .recent_events
            .iter()
            .map(|event| event.trim())
            .filter(|event| !event.is_empty())
            .collect::<Vec<_>>();
        if !events.is_empty() {
            lines.push("最近发生：".into());
            lines.extend(events.into_iter().map(|event| format!("- {event}")));
        }
        if !self.notes.trim().is_empty() {
            lines.push(format!("补充：{}", self.notes.trim()));
        }
        lines.join("\n")
    }
}
