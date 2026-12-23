//! 小说改写的提示词与字段继承规则。

use super::*;

pub(crate) fn remix_messages(draft: &Value, instruction: &str) -> Vec<InMessage> {
    let current = serde_json::to_string(draft).unwrap_or_else(|_| "{}".to_string());
    let system = "你是小说改编编辑，只按用户这次的要求改故事圣经。\
不要预设穿越、系统、重生、称帝等桥段，用户没写就不要加；\
如果用户要求“我/主角/穿越者”进入故事，必须把这个人写进 character_graph 和 characters，名字用用户给的称呼或“主角”，并至少进入一个 scenes.cast；\
如果用户要求系统/金手指，把规则写进 world.entries，不要把系统当人物卡硬造；\
用户没要求改的字段尽量保留，不要顺手重写整本。\
可以按用户要求换大纲、换剧情、增删角色或场景，但人物和场景必须服务同一套世界设定。\
不做分镜，不写镜头表。输出单个 JSON，字段与输入一致：title/logline/genre/tone/world/outline/character_graph/characters/scenes。\
world.entries 必须保留 comment/kind/keys/secondary_keys/content/constant/priority/evidence；characters 保留 role/voice/relationships/knows/unknown/playable；scenes 保留 place/time/entry/exit/starter。\
character_graph 记录全部人物和别名，characters 只放需要建卡的角色；scenes 必须是可演场景，带 cast、goal、opening。";
    let user = format!(
        "改编要求：{instruction}\n\n当前故事圣经：\n{current}\n\n只按上面的要求改，输出完整 JSON。"
    );
    vec![
        InMessage::new("system", system),
        InMessage::new("user", user),
    ]
}

pub(crate) fn inherit_missing_fields(draft: &mut Value, previous: &Value) {
    let Some(object) = draft.as_object_mut() else {
        return;
    };
    for key in [
        "title",
        "logline",
        "genre",
        "tone",
        "world",
        "outline",
        "character_graph",
        "characters",
        "scenes",
    ] {
        if object.get(key).map(Value::is_null).unwrap_or(true)
            && let Some(value) = previous.get(key)
        {
            object.insert(key.to_string(), value.clone());
        }
    }
}

pub(crate) fn remix_requirement_issues(instruction: &str, draft: &Value) -> Vec<String> {
    let mut issues = Vec::new();
    let wants_protagonist = ["穿越", "主角", "成为", "带入"]
        .iter()
        .any(|word| instruction.contains(word));
    let characters = array_field(draft, "characters");
    let protagonist = characters.iter().find(|character| {
        let name = string_field(character, "name");
        let description = string_field(character, "description");
        let tagline = string_field(character, "tagline");
        let tags = string_list(character, "tags");
        name.contains("主角")
            || name.contains("穿越")
            || description.contains("穿越")
            || tagline.contains("穿越")
            || tags
                .iter()
                .any(|tag| tag.contains("主角") || tag.contains("穿越"))
    });
    if wants_protagonist {
        match protagonist {
            None => issues.push("用户要求加入主角/穿越者，但角色表没有主角卡".into()),
            Some(character) => {
                let name = string_field(character, "name");
                let in_scene = array_field(draft, "scenes")
                    .iter()
                    .any(|scene| string_list(scene, "cast").iter().any(|cast| cast == &name));
                if !in_scene {
                    issues.push(format!("主角「{name}」没有进入任何场景的 cast"));
                }
            }
        }
    }
    if instruction.contains("系统") {
        let has_system = draft
            .get("world")
            .map(|world| array_field(world, "entries"))
            .unwrap_or_default()
            .iter()
            .any(|entry| {
                let content = string_field(entry, "content");
                content.contains("系统") || content.contains("金手指")
            });
        if !has_system {
            issues.push("用户要求系统/金手指，但世界书没有写系统规则".into());
        }
    }
    issues
}
