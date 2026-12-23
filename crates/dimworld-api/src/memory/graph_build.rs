//! 记忆图谱节点、边与标签构建。

use super::*;

pub(crate) fn graph_kind(record: &MemoryRecord) -> &'static str {
    match &record.kind {
        MemoryKind::Relationship => "relationship",
        MemoryKind::Promise => "task",
        MemoryKind::Event => "event",
        MemoryKind::WorldState => "state",
        MemoryKind::Fact | MemoryKind::Preference | MemoryKind::Secret | MemoryKind::Summary => {
            if graph_is_item(record) {
                "item"
            } else {
                "fact"
            }
        }
    }
}

pub(crate) fn graph_kind_label(kind: &str) -> &'static str {
    match kind {
        "relationship" => "关系",
        "task" => "任务",
        "item" => "物品",
        "event" => "事件",
        "state" => "状态",
        _ => "事实",
    }
}

pub(crate) fn graph_is_item(record: &MemoryRecord) -> bool {
    if record
        .tags
        .iter()
        .any(|tag| matches!(tag.as_str(), "物品" | "道具" | "item"))
    {
        return true;
    }
    const ITEM_WORDS: &[&str] = &[
        "灵石",
        "丹药",
        "伤药",
        "药膏",
        "令牌",
        "符",
        "剑",
        "刀",
        "匕首",
        "硬币",
        "铜钱",
        "银两",
        "地图",
        "钥匙",
        "储物袋",
        "法宝",
        "玉佩",
        "玉简",
        "书",
        "卷轴",
        "酒",
        "茶",
    ];
    ITEM_WORDS.iter().any(|word| record.text.contains(word))
}

pub(crate) fn graph_label(value: &str, max_chars: usize) -> String {
    let text = value.trim();
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars).collect();
    out.push('…');
    out
}

pub(crate) fn graph_subject_label(subject: &str) -> String {
    match subject {
        "user" => "用户".into(),
        value => value
            .strip_prefix("character:")
            .or_else(|| value.strip_prefix("group:"))
            .or_else(|| value.strip_prefix("world:"))
            .unwrap_or(value)
            .to_string(),
    }
}

pub(crate) fn build_memory_graph(
    scope: MemoryScope,
    root_label: String,
    root_subject: Option<&str>,
    records: Vec<MemoryRecord>,
) -> MemoryGraphResponse {
    let mut nodes = vec![MemoryGraphNode {
        id: "root".into(),
        label: root_label,
        kind: "character".into(),
        detail: scope.owner_key(),
        importance: 100,
        record_id: None,
    }];
    let mut edges = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    let mut seen_subjects = std::collections::BTreeSet::new();
    for record in records {
        let kind = graph_kind(&record);
        *counts.entry(kind.to_string()).or_insert(0) += 1;
        let node_id = format!("memory:{}", record.id);
        nodes.push(MemoryGraphNode {
            id: node_id.clone(),
            label: graph_label(&record.text, 44),
            kind: kind.into(),
            detail: record.text.clone(),
            importance: record.importance,
            record_id: Some(record.id.clone()),
        });
        edges.push(MemoryGraphEdge {
            source: "root".into(),
            target: node_id.clone(),
            label: graph_kind_label(kind).into(),
            kind: kind.into(),
        });
        if let Some(subject) = record
            .subject
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            && root_subject != Some(subject)
        {
            let subject_id = format!("subject:{subject}");
            if seen_subjects.insert(subject_id.clone()) {
                nodes.push(MemoryGraphNode {
                    id: subject_id.clone(),
                    label: graph_subject_label(subject),
                    kind: "entity".into(),
                    detail: subject.to_string(),
                    importance: 60,
                    record_id: None,
                });
            }
            edges.push(MemoryGraphEdge {
                source: subject_id.clone(),
                target: node_id,
                label: "关于".into(),
                kind: "subject".into(),
            });
            if kind == "relationship" {
                edges.push(MemoryGraphEdge {
                    source: "root".into(),
                    target: subject_id,
                    label: graph_label(&record.text, 22),
                    kind: "relationship".into(),
                });
            }
        }
    }
    let owner = scope.owner_key();
    MemoryGraphResponse {
        scope,
        owner,
        nodes,
        edges,
        counts,
    }
}
