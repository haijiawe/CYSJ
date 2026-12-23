//! 旁白输出解析与镜头卡规整。

use super::*;

pub(super) fn narrator_json_value(raw: &str) -> Option<Value> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let unfenced = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|rest| rest.trim_start())
        .map(|rest| rest.strip_suffix("```").unwrap_or(rest).trim())
        .unwrap_or(trimmed);
    serde_json::from_str::<Value>(unfenced).ok().or_else(|| {
        let start = unfenced.find('{')?;
        let end = unfenced.rfind('}')?;
        (end > start)
            .then(|| serde_json::from_str::<Value>(&unfenced[start..=end]).ok())
            .flatten()
    })
}

pub(super) fn narrator_payload(raw: &str) -> Option<(String, Option<SceneCamera>)> {
    let value = narrator_json_value(raw)?;
    let text = value
        .get("text")
        .and_then(Value::as_str)
        .map(str::to_string)?;
    let camera = value.get("camera").and_then(camera_from_value);
    Some((text, camera))
}

pub(super) fn camera_from_value(value: &Value) -> Option<SceneCamera> {
    let object = value.as_object()?;
    let camera = SceneCamera {
        shot: object
            .get("shot")
            .and_then(Value::as_str)
            .map(normalize_shot)
            .unwrap_or_default(),
        focus: object
            .get("focus")
            .and_then(Value::as_str)
            .map(clip_camera_field)
            .unwrap_or_default(),
        sound: object
            .get("sound")
            .and_then(Value::as_str)
            .map(clip_camera_field)
            .unwrap_or_default(),
        light: object
            .get("light")
            .and_then(Value::as_str)
            .map(clip_camera_field)
            .unwrap_or_default(),
        movement: object
            .get("movement")
            .or_else(|| object.get("move"))
            .and_then(Value::as_str)
            .map(clip_camera_field)
            .unwrap_or_default(),
    };
    (!camera.is_empty()).then_some(camera)
}

pub(super) fn normalize_shot(raw: &str) -> String {
    let trimmed = raw.trim().to_ascii_lowercase();
    match trimmed.as_str() {
        "特写" | "close" | "closeup" | "close-up" => "close".to_string(),
        "近景" | "medium close" | "medium_close" => "medium".to_string(),
        "中景" | "medium" | "medium shot" => "medium".to_string(),
        "全景" | "wide" | "wide shot" | "establishing" => "wide".to_string(),
        "细节" | "detail" | "insert" => "detail".to_string(),
        _ => clip_camera_field(raw),
    }
}

pub(super) fn clip_camera_field(raw: &str) -> String {
    // 镜头卡是中文场面提示；模型偶尔会把 "newly" 这类英文副词混进 focus。
    // 这层只做清理，不改变正文；正文的英文泄漏由角色输出的 latin_leak 检查负责。
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|ch| !ch.is_ascii_alphabetic())
        .collect();
    cleaned
        .trim()
        .trim_matches(|ch: char| ch == '。' || ch == '，' || ch == ',' || ch == '；')
        .chars()
        .take(48)
        .collect()
}

pub(super) fn parse_narrator_payload(raw: &str) -> (String, Option<SceneCamera>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (String::new(), None);
    }
    let (candidate, camera) = match narrator_payload(trimmed) {
        Some((text, camera)) => (text, camera),
        None => {
            let unfenced = trimmed
                .strip_prefix("```json")
                .or_else(|| trimmed.strip_prefix("```"))
                .map(|rest| rest.trim_start())
                .map(|rest| rest.strip_suffix("```").unwrap_or(rest).trim())
                .unwrap_or(trimmed);
            (unfenced.to_string(), None)
        }
    };
    let cleaned = candidate
        .trim()
        .trim_matches('"')
        .trim_start_matches("旁白：")
        .trim_start_matches("旁白:")
        .trim()
        .to_string();
    (cleaned.chars().take(NARRATOR_TEXT_LIMIT).collect(), camera)
}
