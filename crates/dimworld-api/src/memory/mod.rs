//! 记忆：抽取、去重、CRUD、按 scope 召回、上下文预览，以及后台自动维护。

use super::*;
use crate::scene;
use dimworld_contract::{MemoryGraphEdge, MemoryGraphNode};

mod context;
mod embedding;
mod extract;
mod handlers;
mod overview;
mod summary;

pub(crate) use context::{
    ContextPreviewQuery, context_preview, spawn_auto_memory_maintenance,
    spawn_group_auto_memory_maintenance,
};
pub(crate) use extract::{ExtractMemoryRequest, extract_chat_memory, extract_group_memory};
#[cfg(test)]
pub(crate) use extract::{memory_texts_near_duplicate, memory_transcript};
pub(crate) use handlers::{
    archive_memory, create_memory, delete_memory, facts_json, list_memory, memory_graph,
    purge_memory, recall_memory_api, update_memory,
};
pub(crate) use overview::{
    memory_hits_json, memory_overview, recall_group_memory_bundle, recall_memory_bundle,
    validate_memory_record,
};
pub(crate) use summary::{ContextRequest, summarize_group_memory, summarize_memory};

#[cfg(test)]
mod tests {
    use super::context::plan_auto_summary;
    use super::extract::{belief_trust_delta, relationship_target_id};
    use super::handlers::build_memory_graph;
    use super::*;
    fn record(id: &str, kind: MemoryKind, text: &str, subject: Option<&str>) -> MemoryRecord {
        MemoryRecord {
            id: id.into(),
            scope: MemoryScope::Chat {
                character_id: "shen".into(),
                chat_id: "c1".into(),
            },
            kind,
            text: text.into(),
            subject: subject.map(str::to_string),
            ..Default::default()
        }
    }

    #[test]
    fn graph_groups_relationship_tasks_items_and_events() {
        let graph = build_memory_graph(
            MemoryScope::Chat {
                character_id: "shen".into(),
                chat_id: "c1".into(),
            },
            "沈照微".into(),
            Some("character:shen"),
            vec![
                record(
                    "m1",
                    MemoryKind::Relationship,
                    "沈照微对沈砚之保持戒备",
                    Some("user"),
                ),
                record(
                    "m2",
                    MemoryKind::Promise,
                    "腊月二十归还三枚灵石",
                    Some("user"),
                ),
                record("m3", MemoryKind::Event, "丹房炸炉", None),
                record(
                    "m4",
                    MemoryKind::Fact,
                    "沈砚之随身带着一枚旧硬币",
                    Some("user"),
                ),
            ],
        );
        assert_eq!(graph.counts.get("relationship"), Some(&1));
        assert_eq!(graph.counts.get("task"), Some(&1));
        assert_eq!(graph.counts.get("event"), Some(&1));
        assert_eq!(graph.counts.get("item"), Some(&1));
        assert_eq!(graph.nodes.len(), 6); // root + 用户 + 4 条记忆
        assert!(graph.edges.iter().any(|edge| edge.kind == "relationship"));
    }

    #[test]
    fn trust_delta_reads_sentiment_and_confidence() {
        assert_eq!(belief_trust_delta("她开始信任他", 0.5), 3);
        assert_eq!(belief_trust_delta("她仍然戒备，甚至带着敌意", 1.0), -16);
        assert_eq!(belief_trust_delta("她记下了三枚灵石", 1.0), 0);
    }

    #[test]
    fn relationship_target_falls_back_to_alias_in_text() {
        let aliases = vec![
            ("沈照微".to_string(), "character:shen".to_string()),
            ("试炼者".to_string(), "user".to_string()),
            ("用户".to_string(), "user".to_string()),
        ];
        assert_eq!(
            relationship_target_id(
                "沈照微欠试炼者一条命",
                Some("character:shen"),
                "shen",
                &aliases
            ),
            "user"
        );
        assert_eq!(
            relationship_target_id("沈照微警惕沈砚之", Some("user"), "shen", &aliases),
            "user"
        );
        assert_eq!(
            relationship_target_id("沈照微只是记着", Some("character:shen"), "shen", &aliases),
            "user"
        );
        assert_eq!(
            relationship_target_id(
                "沈照微警惕沈砚之",
                Some("character:other"),
                "shen",
                &aliases
            ),
            "other"
        );
    }

    #[test]
    fn auto_summary_waits_until_the_context_is_almost_full() {
        let tokens = vec![150usize; 60];
        assert_eq!(
            plan_auto_summary(&tokens, 0, 16, 524_288, 0.70, 0.15, 0.25),
            None
        );
        // 60 条、每条 150 token，只用了 9K，远没到 512K 的 70%；
        // 同样的历史在旧 8K 窗口里已经该压缩了。
        // 8K 窗口的 15% 约 1.2K，按 150 token/条约留 9 条。
        assert_eq!(
            plan_auto_summary(&tokens, 0, 16, 8_192, 0.70, 0.15, 0.25),
            Some(9)
        );
    }

    #[test]
    fn auto_summary_keeps_a_recent_window_by_tokens() {
        let tokens = vec![800usize; 500];
        let keep =
            plan_auto_summary(&tokens, 0, 16, 524_288, 0.70, 0.15, 0.25).expect("should compress");
        // 512K 的 15% 约 78K，按 800 token/条约留 98 条。
        assert!((92..=104).contains(&keep), "keep={keep}");
        assert_eq!(
            plan_auto_summary(&tokens, 395, 16, 524_288, 0.70, 0.15, 0.25),
            None
        );
        // 压缩后只新增 105 条（84K）还不够 25% 窗口，不重复压缩。
        assert_eq!(
            plan_auto_summary(&tokens, 350, 16, 524_288, 0.70, 0.15, 0.25),
            None
        );
    }
}
