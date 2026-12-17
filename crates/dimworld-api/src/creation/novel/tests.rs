use super::book::{array_field, build_book, merge_chapter_book};
use super::draft::{inherit_missing_fields, remix_messages, remix_requirement_issues};
use super::search::snippet_for_query;
use super::text::{dialogue_ratio, split_whole_book};
use super::*;

fn valid_draft() -> Value {
    json!({
        "title": "长夜列车",
        "logline": "一个怕黑的列车员，在末班车上捡到一位自称乘客的少女。",
        "genre": ["都市", "怪谈"],
        "tone": "轻喜剧",
        "world": {
            "book_name": "长夜列车",
            "entries": [
                {"comment": "长夜列车", "kind": "era", "keys": ["长夜列车", "末班车"], "content": "长夜列车是一列只在午夜后发车的城际列车，车厢永远停在第十三号站台，乘客上车后不能在中途打开车窗，否则会被站台遗忘。", "constant": true, "priority": 95, "evidence": "末班车从第十三站台发车"},
                {"comment": "车票规则", "kind": "rule", "keys": ["车票", "补票"], "content": "车票背面写着乘客最想忘记的一件事，查票时不能替别人回答票面问题；无票乘客必须说出一个真实目的地，否则列车会多出一节车厢。", "constant": false, "priority": 90, "evidence": "车票背面有字"},
                {"comment": "乘务室", "kind": "place", "keys": ["乘务室", "灯绳"], "content": "乘务室在第三节车厢尽头，灯绳只能由当班列车员拉动；灯灭后车厢里会多出一位乘客，重新点灯也不能让这位乘客消失。", "constant": false, "priority": 65, "evidence": "乘务室的灯不能关"},
                {"comment": "列车段", "kind": "faction", "keys": ["列车段", "老列车长"], "content": "列车段是长夜列车的运营者，老列车长负责处理无票乘客和失踪车厢；他们知道列车的部分规则，但不会向新列车员解释全部真相。", "constant": false, "priority": 65, "evidence": "老列车长在终点站等"},
                {"comment": "无影乘客", "kind": "conflict", "keys": ["无影乘客", "没有影子"], "content": "无影乘客是长夜列车最危险的异常：他们没有影子，能坐在任何空座上，却不能被查票；一旦被列车员确认身份，就会开始追问列车员自己的名字。", "constant": false, "priority": 55, "evidence": "阿萤没有影子"},
                {"comment": "旧事故", "kind": "history", "keys": ["旧事故", "第十三站台"], "content": "十三年前，长夜列车在第十三站台发生过一次脱轨事故，官方记录说无人伤亡；列车段内部却把那天称为“少了一车人”，旧车票至今仍在乘务室抽屉里。", "constant": false, "priority": 35, "evidence": "乘务室抽屉里的旧车票"}
            ]
        },
        "outline": [
            {"act": "第一幕", "title": "末班车", "summary": "主角捡到少女", "beats": ["查票", "发现她没有影子"]},
            {"act": "第二幕", "title": "终点站", "summary": "两人面对列车长", "beats": ["逃票", "谈判"]}
        ],
        "characters": [
            {"name": "林晚", "tagline": "末班车列车员", "role": "protagonist", "description": "怕黑，嘴硬，负责查票", "personality": "吐槽役，遇事先顶嘴", "voice": "短句，先反问再回答", "relationships": "和阿萤是查票与被查的关系", "knows": ["末班车零点后发车", "乘务室的灯不能关"], "unknown": ["阿萤没有影子的原因"], "scenario": "查票", "first_mes": "票呢？", "mes_example": "{{user}}: 没票\n{{char}}: 那就下车。", "tags": ["主角"], "playable": true},
            {"name": "阿萤", "tagline": "没有影子的乘客", "role": "support", "description": "自称坐过站，躲在座位下", "personality": "天然，答非所问", "voice": "轻声，句子很短", "relationships": "被林晚查票", "knows": ["自己坐过站"], "unknown": ["自己为什么没有影子"], "scenario": "躲在座位下", "first_mes": "别开灯。", "mes_example": "{{user}}: 你是谁？\n{{char}}: 乘客。", "tags": ["女主"], "playable": false}
        ],
        "scenes": [
            {"name": "末班车查票", "mode": "group", "cast": ["林晚", "阿萤"], "place": "末班车车厢", "time": "午夜", "scene": "午夜，末班车车厢", "goal": "查清阿萤的票", "entry": "列车员开始查票", "exit": "阿萤说出目的地", "opening": "灯闪了一下。林晚捏着票夹，看见座位下露出一截白色的裙角。", "speaker": "林晚", "starter": true},
            {"name": "乘务室", "mode": "single", "cast": ["林晚"], "place": "乘务室", "time": "午夜", "scene": "乘务室", "goal": "决定是否关灯", "entry": "查票结束后回到乘务室", "exit": "灯绳被拉动", "opening": "林晚把门反锁，灯绳就在手边。", "speaker": "林晚", "starter": false}
        ]
    })
}

#[test]
fn snippet_for_query_handles_expanding_lowercase_characters() {
    let text = format!("İ{}", "中文段落内容用于测试检索".repeat(6));
    let snippet = snippet_for_query(&text, "中文").expect("应能检索到中文片段");
    assert!(snippet.contains("中文段落内容用于测试检索"));
}

#[test]
fn remix_prompt_follows_user_without_presetting_plot() {
    let messages = remix_messages(&valid_draft(), "把大纲改成我穿越到三国，自带皇帝系统");
    let system = &messages[0].content;
    assert!(system.contains("不要预设穿越"));
    assert!(system.contains("只按用户这次的要求"));
    assert!(messages[1].content.contains("把大纲改成我穿越到三国"));
}

#[test]
fn remix_inherits_fields_the_model_leaves_out() {
    let mut draft = json!({"outline": [{"act": "新第一幕"}]});
    inherit_missing_fields(&mut draft, &valid_draft());
    assert_eq!(draft["title"], valid_draft()["title"]);
    assert_eq!(draft["characters"].as_array().unwrap().len(), 2);
}

#[test]
fn more_than_eight_characters_are_not_rejected() {
    let mut draft = valid_draft();
    let base = draft["characters"][0].clone();
    for index in 0..9 {
        let mut character = base.clone();
        character["name"] = json!(format!("角色{index}"));
        draft["characters"].as_array_mut().unwrap().push(character);
    }
    let issues = novel_issues(&draft);
    assert!(
        !issues.iter().any(|issue| issue.contains("超过 8")),
        "{issues:?}"
    );
}

#[test]
fn remix_flags_missing_protagonist_and_system() {
    let mut draft = valid_draft();
    for character in draft["characters"].as_array_mut().unwrap() {
        character["tags"] = json!([]);
    }
    let issues = remix_requirement_issues("我穿越成少帝，自带皇帝系统，把大纲改成三国", &draft);
    assert!(issues.iter().any(|issue| issue.contains("主角")));
    assert!(issues.iter().any(|issue| issue.contains("系统")));
}

#[test]
fn split_whole_book_by_heading_and_chunks_long_chapters() {
    let long = "夜".repeat(MAX_CHAPTER_CHARS + 500);
    let text = format!("第一章 起始\n短正文 “你好”。\n第二章 长夜\n{long}");
    let chapters = split_whole_book(&text);
    assert_eq!(chapters.len(), 3);
    assert_eq!(chapters[0].0, "第一章 起始");
    assert_eq!(chapters[1].0, "第二章 长夜（1/2）");
    assert_eq!(chapters[2].0, "第二章 长夜（2/2）");
    assert!(
        chapters
            .iter()
            .all(|(_, body)| body.chars().count() <= MAX_CHAPTER_CHARS)
    );
    assert!(dialogue_ratio("“你好呀”\n旁白") > 0.0);
}

#[test]
fn split_chunks_single_chunk_keeps_whole_chapter() {
    let text = format!(
        "第1节\n{}\n第2节\n{}",
        "雨".repeat(20_000),
        "风".repeat(8_000)
    );
    let chunks = split_chunks(&text, 30_000, 1);
    assert_eq!(chunks.len(), 1);
    assert!(chunks[0].contains("第1节"));
    assert!(chunks[0].contains("第2节"));
    assert!(chunks[0].contains("风"));
}

#[test]
fn split_chunks_keeps_head_and_tail() {
    let text = (1..=80)
        .map(|index| format!("第{}章\n{}", index, "雨".repeat(400)))
        .collect::<Vec<_>>()
        .join("\n");
    let chunks = split_chunks(&text, 2_000, 4);
    assert_eq!(chunks.len(), 4);
    assert!(chunks[0].contains("第1章"));
    assert!(chunks[3].contains("第80章"));
}

#[test]
fn valid_draft_passes_checks() {
    assert!(
        novel_issues(&valid_draft()).is_empty(),
        "{:?}",
        novel_issues(&valid_draft())
    );
}

#[test]
fn bad_cast_and_missing_outline_are_reported() {
    let mut draft = valid_draft();
    draft["outline"] = json!([]);
    draft["scenes"][0]["cast"] = json!(["不存在的人"]);
    let issues = novel_issues(&draft);
    assert!(issues.iter().any(|issue| issue.contains("大纲少于")));
    assert!(issues.iter().any(|issue| issue.contains("不在角色表里")));
}

#[test]
fn placeholder_text_is_reported() {
    let mut draft = valid_draft();
    draft["characters"][0]["description"] = json!("姓名、来历未详");
    let issues = novel_issues(&draft);
    assert!(
        issues.iter().any(|issue| issue.contains("资料缺失占位")),
        "{issues:?}"
    );
}

#[test]
fn scene_shortage_is_reported() {
    let mut draft = valid_draft();
    draft["scenes"].as_array_mut().unwrap().truncate(1);
    let issues = novel_issues_with_min(&draft, 2);
    assert!(
        issues.iter().any(|issue| issue.contains("场景只有 1 个")),
        "{issues:?}"
    );
}

#[test]
fn build_book_includes_outline_and_intro() {
    let book = build_book(&valid_draft());
    assert!(
        book.entries
            .values()
            .any(|entry| entry.comment == "主线大纲")
    );
    assert!(
        book.entries
            .values()
            .any(|entry| entry.comment == "故事导语")
    );
    let intro = book
        .entries
        .values()
        .find(|entry| entry.comment == "故事导语")
        .unwrap();
    assert!(intro.content.contains("作品：长夜列车"));
    assert!(
        book.entries.values().filter(|entry| entry.constant).count() <= 3,
        "故事导语不能把常驻条目挤到 3 条以上"
    );
    assert!(book.entries.values().all(|entry| entry.probability == 100));
}

#[test]
fn intro_yields_constant_slot_when_worldbook_already_has_three() {
    let mut draft = valid_draft();
    let entries = draft["world"]["entries"].as_array_mut().unwrap();
    entries[1]["constant"] = json!(true);
    entries[2]["constant"] = json!(true);
    let book = build_book(&draft);
    assert_eq!(
        book.entries.values().filter(|entry| entry.constant).count(),
        3
    );
    let intro = book
        .entries
        .values()
        .find(|entry| entry.comment == "故事导语")
        .unwrap();
    assert!(!intro.constant);
}

#[test]
fn build_book_keeps_worldbook_metadata() {
    let book = build_book(&valid_draft());
    let entry = book
        .entries
        .values()
        .find(|entry| entry.comment == "长夜列车")
        .expect("世界书条目应写入");
    assert!(entry.constant);
    assert_eq!(entry.key, vec!["长夜列车", "末班车"]);
    assert_eq!(entry.extensions["novel"]["kind"], "era");
    assert_eq!(entry.extensions["novel"]["priority"], 95);
}

#[test]
fn enrich_draft_adds_meta_and_start_pack() {
    let mut draft = valid_draft();
    normalize_draft(&mut draft, "长夜列车");
    enrich_draft(&mut draft, 800, 1, "按原著主角视角", 0);
    assert_eq!(draft["meta"]["unit_count"], 2);
    assert_eq!(draft["meta"]["character_count"], 2);
    assert_eq!(draft["meta"]["scene_count"], 2);
    assert_eq!(draft["meta"]["world_entry_count"], 6);
    assert_eq!(draft["start"]["default_role"], "protagonist");
    assert_eq!(draft["start"]["scene"], "末班车查票");
    assert!(!draft["start"]["opening"].as_str().unwrap().is_empty());
    assert!(
        draft["start"]["suggested_actions"]
            .as_array()
            .unwrap()
            .len()
            >= 2
    );
}

#[test]
fn thin_worldbook_entry_is_reported() {
    let mut draft = valid_draft();
    draft["world"]["entries"][0]["content"] = json!("太短");
    let issues = novel_issues(&draft);
    assert!(
        issues.iter().any(|issue| issue.contains("正文太短")),
        "{issues:?}"
    );
}

#[test]
fn duplicate_worldbook_keys_warn_but_do_not_block() {
    let mut draft = valid_draft();
    draft["world"]["entries"][1]["keys"] = json!(["长夜列车"]);
    let issues = novel_issues(&draft);
    assert!(
        !issues.iter().any(|issue| issue.contains("重复")),
        "{issues:?}"
    );
    let warnings = worldbook_warnings(array_field(&draft["world"], "entries"));
    assert!(
        warnings.iter().any(|warning| warning.contains("同时属于")),
        "{warnings:?}"
    );
}

#[test]
fn collective_character_is_reported() {
    let mut draft = valid_draft();
    draft["characters"][0]["name"] = json!("众猴");
    let issues = novel_issues(&draft);
    assert!(
        issues.iter().any(|issue| issue.contains("是群体")),
        "{issues:?}"
    );
}

#[test]
fn normalizes_common_variant_chars() {
    let mut value = json!({
        "name": "水臓洞",
        "scene": "羣猴在靑松林下",
        "nested": ["迺是花果山", 42]
    });
    normalize_value_text(&mut value);
    assert_eq!(value["name"], "水脏洞");
    assert_eq!(value["scene"], "群猴在青松林下");
    assert_eq!(value["nested"][0], "乃是花果山");
    assert_eq!(value["nested"][1], 42);
}

#[test]
fn character_graph_merges_aliases_and_drops_group_names() {
    let graph = normalize_character_graph(&json!({
        "characters": [
            {"name": "林晚", "aliases": ["小林子", ""], "tier": "core", "evidence": "林晚捏着票夹"},
            {"name": "林晚", "aliases": ["重复"], "tier": "core", "evidence": "重复卡"},
            {"name": "众猴", "tier": "minor", "evidence": "群体"},
            {"name": "阿萤", "aliases": ["白衣乘客"], "tier": "support", "evidence": "裙角"}
        ],
        "unresolved": ["那妇人"]
    }));
    let characters = array_field(&graph, "characters");
    assert_eq!(characters.len(), 2);
    assert_eq!(characters[0]["name"], "林晚");
    assert_eq!(characters[0]["aliases"], json!(["小林子"]));
    assert_eq!(characters[1]["tier"], "support");
    assert_eq!(graph["unresolved"], json!(["那妇人"]));
}

#[test]
fn review_issues_drop_blank_and_clamp_to_eight() {
    let mut issues = (1..=9)
            .map(|index| json!({"kind": "missing_scene", "severity": "high", "detail": format!("问题 {index}")}))
            .collect::<Vec<_>>();
    issues.push(json!({"kind": "missing_scene", "detail": " "}));
    let review = normalize_review(&json!({"issues": issues}));
    assert_eq!(review.len(), 8);
    assert_eq!(review[0]["detail"], "问题 1");
    assert_eq!(review[7]["detail"], "问题 8");
}

#[test]
fn review_keeps_structured_target_fields() {
    let review = normalize_review(&json!({
        "issues": [{
            "kind": "missing_scene",
            "severity": "high",
            "target_type": "scene",
            "target_id": "末班车查票",
            "field": "cast",
            "detail": "阿萤没有进入场景",
            "evidence": "场景 cast 只有林晚",
            "fix": "把阿萤加进 cast"
        }]
    }));
    assert_eq!(review[0]["target_type"], "scene");
    assert_eq!(review[0]["target_id"], "末班车查票");
    assert_eq!(review[0]["field"], "cast");
}

#[test]
fn merge_chapter_book_appends_and_keeps_one_intro() {
    let mut book = build_book(&valid_draft());
    let before = book.entries.len();
    let mut chapter_two = valid_draft();
    chapter_two["world"]["entries"][0]["content"] = json!(
        "长夜列车这一夜没有按时刻表发车，第十三号站台的钟停在零点；上车的人都说自己买过票，但没有一个人记得票价。"
    );
    chapter_two["world"]["entries"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "comment": "终点站月台",
                "kind": "place",
                "keys": ["终点站", "月台"],
                "content": "终点站月台没有站牌，只有一盏一直亮着的灯；列车员如果在这里下车，就会忘记自己值过哪一班车。",
                "constant": false,
                "priority": 60,
                "evidence": "列车停在无站牌的月台"
            }));
    chapter_two["outline"] = json!([
        {"act": "第三幕", "title": "终点站月台", "summary": "林晚在无站牌月台做选择。", "beats": ["停车", "看见灯", "决定下车"]}
    ]);
    merge_chapter_book(&mut book, &chapter_two, 2, "chapter-two-hash").unwrap();
    assert!(book.entries.len() > before);
    assert_eq!(
        book.entries
            .values()
            .filter(|entry| entry.comment == "故事导语")
            .count(),
        1
    );
    assert!(
        book.entries
            .values()
            .any(|entry| entry.comment == "第2章·主线大纲")
    );
    let era = book
        .entries
        .values()
        .find(|entry| entry.comment == "长夜列车")
        .unwrap();
    assert!(era.content.contains("【第2章补充】"), "{}", era.content);
    assert_eq!(era.extensions["novel"]["last_chapter"], 2);
    let appended = book
        .entries
        .values()
        .find(|entry| entry.comment == "终点站月台")
        .unwrap();
    assert_eq!(appended.extensions["novel"]["chapter"], 2);
    assert_eq!(
        appended.extensions["novel"]["source_hash"],
        "chapter-two-hash"
    );
    assert!(
        book.entries.values().filter(|entry| entry.constant).count() <= 3,
        "追加后常驻条目必须仍然不超过 3 条"
    );
}
