use super::*;

use super::*;
    #[test]
    fn memory_token_counts_include_cjk_bigrams() {
        let counts = memory_token_counts("小雪在钟楼");
        assert!(counts.contains_key("小"));
        assert!(counts.contains_key("小雪"));
        assert!(counts.contains_key("钟楼"));
        // 单字半权，双字全权：同一次出现，双字更该被当成信号。
        assert!(counts["小雪"] > counts["小"]);
        // 停用字不进索引，也不该和相邻字拼出跨词二元组。
        assert!(!counts.contains_key("在"));
        assert!(!counts.contains_key("雪在"));
        assert!(!counts.contains_key("在钟"));
        // 代词同样不进索引，也不要拼出「他手」这种跨词二元组。
        let pronoun = memory_token_counts("他手怎么了");
        assert!(!pronoun.contains_key("他"));
        assert!(!pronoun.contains_key("他手"));
        assert!(pronoun.contains_key("手"));
    }

    fn recall_record(id: &str, text: &str, importance: u8) -> MemoryRecord {
        MemoryRecord {
            id: id.into(),
            text: text.into(),
            importance,
            confidence: 0.9,
            updated_at_ms: current_time_ms(),
            ..Default::default()
        }
    }

    #[test]
    fn bm25_prefers_rare_term_over_frequent_one() {
        // 「旅店」出现在 4 条里，「Seraphina」只出现在 1 条。
        // 旧口径是「命中词数 / 查询词数」，两者都只算命中 1 个词，拉不开差距；
        // BM25 用 idf 把稀有词顶上去。
        let records = vec![
            recall_record("a", "旅店今天来了三个客人", 20),
            recall_record("b", "旅店的炉火一直烧着", 20),
            recall_record("c", "旅店老板说雪要下三天", 20),
            recall_record("d", "旅店后院的柴房堆满了木头", 20),
            recall_record("e", "Seraphina 答应过春天前还清酒钱", 20),
        ];
        let hits = rank_memory_records(records, "Seraphina 旅店", None, 5);
        assert_eq!(hits[0].record.id, "e", "稀有词应该压过高频词");
        assert_eq!(hits[0].reason, "关键词");
    }

    #[test]
    fn bm25_penalizes_longer_documents_at_equal_term_frequency() {
        let records = vec![
            recall_record("short", "北边的路封了", 50),
            recall_record(
                "long",
                "北边的路封了，旅店里的客人都走不了，柴火快烧完，明天还得去镇上买盐和面粉",
                50,
            ),
        ];
        let hits = rank_memory_records(records, "北边", None, 2);
        assert_eq!(
            hits[0].record.id, "short",
            "同样命中一次，长文档该被长度归一再压下去"
        );
    }

    #[test]
    fn recall_skips_archived_and_expired_records() {
        let now = current_time_ms();
        let mut archived = recall_record("archived", "北边的路被雪封了", 100);
        archived.status = dimworld_domain::MemoryStatus::Archived;
        let mut expired = recall_record("expired", "北边的路暂时封了", 100);
        expired.valid_from_ms = Some(now.saturating_sub(10_000));
        expired.valid_to_ms = Some(now.saturating_sub(5_000));
        let mut future = recall_record("future", "北边的路明天才封", 100);
        future.valid_from_ms = Some(now + 60_000);
        let active = recall_record("active", "北边的路今晚封了", 40);
        let hits = rank_memory_records(vec![archived, expired, future, active], "北边", None, 10);
        let ids: Vec<&str> = hits.iter().map(|hit| hit.record.id.as_str()).collect();
        assert_eq!(ids, vec!["active"]);
    }

    #[test]
    fn semantic_scores_promote_records_without_keyword_overlap() {
        let records = vec![
            recall_record("mine", "掌柜把铜钥匙藏在柜台下面的暗格里", 20),
            recall_record("filler", "门外积雪已经没过脚踝", 80),
        ];
        let mut scores = std::collections::HashMap::new();
        scores.insert("mine".to_string(), 0.8);
        let hits =
            rank_memory_records_with_semantics(records, "怎么打开地窖", None, 2, None, &scores);
        assert_eq!(hits[0].record.id, "mine");
        assert_eq!(hits[0].reason, "语义");
        assert!(hits[0].score > 0.49, "语义命中应落在命中分数带");
        assert_eq!(hits[1].reason, "重要/最近");
        assert!(hits[1].score <= 0.49);
    }

    #[test]
    fn semantic_score_below_threshold_and_keyword_merge_are_handled() {
        let records = vec![recall_record("clock", "钟楼每天黄昏敲钟", 50)];
        let mut weak = std::collections::HashMap::new();
        weak.insert("clock".to_string(), 0.29);
        let hits =
            rank_memory_records_with_semantics(records.clone(), "月亮", None, 1, None, &weak);
        assert_ne!(hits[0].reason, "语义");
        assert!(hits[0].score <= 0.49, "低于阈值的语义分不进入命中组");

        let mut scores = std::collections::HashMap::new();
        scores.insert("clock".to_string(), 0.6);
        let hits = rank_memory_records_with_semantics(records, "钟楼", None, 1, None, &scores);
        assert_eq!(hits[0].reason, "关键词+语义");
        assert!(hits[0].score > 0.9);
    }

    #[test]
    fn recall_falls_back_to_importance_when_nothing_matches() {
        let records = vec![
            recall_record("vip", "旅店从不给陌生人赊账", 100),
            recall_record("filler", "院子里的雪积到膝盖", 10),
        ];
        // 「月亮」两个字和两条记忆都没有交集，走兜底分支。
        let hits = rank_memory_records(records, "月亮", None, 2);
        assert_eq!(hits[0].record.id, "vip", "没有关键词命中时按重要性兜底");
        assert!(hits.iter().all(|hit| hit.reason != "关键词"));
        assert!(
            hits.iter().all(|hit| hit.score <= 0.49),
            "兜底组必须落在 0.49 以下，不能被误判成命中"
        );
    }

    /// 改动前的分词：不分停用字、不记词频。
    fn legacy_tokens(text: &str) -> std::collections::HashSet<String> {
        let lower = text.to_lowercase();
        let mut out = std::collections::HashSet::new();
        for word in lower.split(|ch: char| !ch.is_alphanumeric()) {
            if !word.is_empty() {
                out.insert(word.to_string());
            }
        }
        let chars: Vec<char> = lower.chars().collect();
        for ch in &chars {
            if is_cjk(*ch) {
                out.insert(ch.to_string());
            }
        }
        for pair in chars.windows(2) {
            if pair.iter().all(|ch| is_cjk(*ch)) {
                out.insert(format!("{}{}", pair[0], pair[1]));
            }
        }
        out
    }

    /// 改动前的打分：交集比 + 三个结构特征线性相加。
    fn legacy_top_ids(records: &[MemoryRecord], query: &str, limit: usize) -> Vec<String> {
        let query_tokens = legacy_tokens(query);
        let now = current_time_ms();
        let mut scored: Vec<(String, f32)> = records
            .iter()
            .map(|record| {
                let tokens = legacy_tokens(&record.text);
                let overlap = if query_tokens.is_empty() {
                    0.0
                } else {
                    query_tokens.intersection(&tokens).count() as f32 / query_tokens.len() as f32
                };
                let age_days = now.saturating_sub(record.updated_at_ms) as f32 / 86_400_000.0;
                let recency = (1.0 - (age_days / 30.0)).clamp(0.0, 1.0);
                let importance = record.normalized_importance() as f32 / 100.0;
                let confidence = record.normalized_confidence();
                (
                    record.id.clone(),
                    0.40 * overlap + 0.25 * importance + 0.15 * recency + 0.12 * confidence,
                )
            })
            .collect();
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.into_iter().take(limit).map(|(id, _)| id).collect()
    }

    #[test]
    fn bm25_beats_overlap_on_a_mixed_query_set() {
        // 20 条记忆 + 20 条查询，前十条含专有名词，后十条是代词/泛化问法。
        let records = vec![
            recall_record("m01", "Seraphina 是旅店的主人，三十岁上下，黑发", 60),
            recall_record("m02", "旅店地窖里存着三桶麦酒", 40),
            recall_record("m03", "Rowan 是常驻旅店的吟游诗人，随身带一把旧鲁特琴", 50),
            recall_record("m04", "北境的冬天会持续五个月，路上积雪齐腰", 30),
            recall_record("m05", "Seraphina 答应过春天前还清欠磨坊主的钱", 70),
            recall_record("m06", "钟楼的钥匙由老神父保管", 40),
            recall_record("m07", "旅店后院有一口井，井水冬暖夏凉", 20),
            recall_record("m08", "Rowan 右手小指缺了一截，是年轻时被琴弦割断的", 30),
            recall_record("m09", "镇上的集市每七天开一次，在钟楼广场", 25),
            recall_record("m10", "Seraphina 不喜欢别人打听她手臂上的旧伤", 65),
            recall_record("m11", "旅店二楼有六间客房，靠街的三间冬天漏风", 20),
            recall_record("m12", "老神父养了一只三条腿的猫，叫灰斑", 15),
            recall_record("m13", "磨坊主姓法尔，性子刻薄，收账时从不宽限", 35),
            recall_record("m14", "旅店的招牌是一盏铁皮灯笼，从不开火", 20),
            recall_record("m15", "Rowan 每晚在壁炉边唱同一首关于雪原的旧歌", 30),
            recall_record("m16", "北境的领主三年没来过这个镇子", 40),
            recall_record("m17", "Seraphina 的围裙口袋里总揣着一把短刀", 55),
            recall_record("m18", "地窖的木门受潮变形，要用肩膀顶才开得动", 15),
            recall_record("m19", "集市上用银币，铜币只在小铺里流通", 20),
            recall_record("m20", "雪原深处有座废弃的哨塔，据说是上一场战争留下的", 25),
        ];
        // 每条查询给出「首选答案 + 也算对的候选」。有些记忆本来就互为正确答案，
        // 比如 m01 和 m17 都在讲 Seraphina 是谁，picking 哪条不该算错。
        let cases: [(&str, &[&str]); 20] = [
            ("Seraphina 是谁", &["m01", "m17", "m10"]),
            ("Rowan 的琴", &["m03", "m08"]),
            ("钟楼钥匙在谁手上", &["m06"]),
            ("法尔这个人", &["m13"]),
            ("灰斑", &["m12"]),
            ("鲁特琴", &["m03"]),
            ("地窖的门怎么开", &["m18", "m02"]),
            ("哨塔", &["m20"]),
            ("铁皮灯笼", &["m14"]),
            ("银币", &["m19"]),
            ("她答应过什么", &["m05"]),
            ("谁欠了钱", &["m05"]),
            ("冬天的雪会下多久", &["m04"]),
            ("客栈里有几间房", &["m11"]),
            ("那只猫叫什么", &["m12"]),
            ("他手怎么了", &["m08"]),
            ("领主", &["m16"]),
            ("井水", &["m07"]),
            ("集市多久一次", &["m09"]),
            ("围裙", &["m17"]),
        ];

        let mut new_top1 = 0;
        let mut new_hit3 = 0;
        let mut old_top1 = 0;
        let mut old_hit3 = 0;
        let mut diffs = Vec::new();
        for (query, accepted) in cases {
            let new_ids: Vec<String> = rank_memory_records(records.clone(), query, None, 3)
                .into_iter()
                .map(|hit| hit.record.id)
                .collect();
            let old_ids = legacy_top_ids(&records, query, 3);
            let preferred = accepted[0];
            if new_ids.first().map(String::as_str) == Some(preferred) {
                new_top1 += 1;
            }
            if old_ids.first().map(String::as_str) == Some(preferred) {
                old_top1 += 1;
            }
            if new_ids.iter().any(|id| id == preferred) {
                new_hit3 += 1;
            }
            if old_ids.iter().any(|id| id == preferred) {
                old_hit3 += 1;
            }
            if !new_ids.iter().any(|id| id == preferred) {
                diffs.push(format!(
                    "前三未命中：{query} → 期望 {preferred}，新前三 {:?}，旧前三 {:?}",
                    new_ids, old_ids
                ));
            } else if new_ids.first().map(String::as_str) != Some(preferred) {
                diffs.push(format!(
                    "top1 让位：{query} → 首选 {preferred}，新前三 {:?}",
                    new_ids
                ));
            }
        }
        println!(
            "top1 首选命中：旧 {old_top1}/20，新 {new_top1}/20；top3 首选命中：旧 {old_hit3}/20，新 {new_hit3}/20"
        );
        for line in &diffs {
            println!("  前三未命中：{line}");
        }
        // 真正决定注入质量的是前六条里有没有答案（每个 scope 取 6 条），
        // top1 只是参考：语料里本来就存在互为正确答案的条目。
        assert!(
            new_hit3 > old_hit3,
            "top3 必须严格优于旧口径：旧 {old_hit3}，新 {new_hit3}"
        );
    }

    #[test]
    fn newer_revision_suppresses_older_contradiction() {
        let mut old = recall_record("old", "沈照微信任沈砚之", 60);
        old.subject = Some("character:shen".into());
        old.kind = MemoryKind::Relationship;
        old.updated_at_ms = current_time_ms().saturating_sub(3_600_000);
        let mut new = recall_record("new", "沈照微不再信任沈砚之", 60);
        new.subject = Some("character:shen".into());
        new.kind = MemoryKind::Relationship;
        new.updated_at_ms = current_time_ms();
        let hits = rank_memory_records(vec![old, new], "沈照微 信任 沈砚之", None, 6);
        let ids: Vec<&str> = hits.iter().map(|hit| hit.record.id.as_str()).collect();
        assert!(ids.contains(&"new"));
        assert!(
            !ids.contains(&"old"),
            "同主体同类型的旧事实应让位给更新版本：{ids:?}"
        );
    }

    #[test]
    fn perspective_boosts_character_related_memory_within_band() {
        let mut mine = recall_record("mine", "她记得钟楼的钥匙在神父手里", 50);
        mine.subject = Some("character:shen".into());
        let other = recall_record("other", "钟楼的钥匙挂在门房墙上", 50);
        let perspective = RecallPerspective {
            viewer_id: "shen".into(),
            viewer_name: "沈照微".into(),
        };
        let plain = rank_memory_records(vec![mine.clone(), other.clone()], "钟楼钥匙", None, 6);
        let biased =
            rank_memory_records_for(vec![mine, other], "钟楼钥匙", None, 6, Some(&perspective));
        let plain_mine = plain
            .iter()
            .find(|hit| hit.record.id == "mine")
            .expect("mine");
        let biased_mine = biased
            .iter()
            .find(|hit| hit.record.id == "mine")
            .expect("mine");
        assert!(biased_mine.score > plain_mine.score);
        assert!(biased_mine.reason.contains("视角"));
        assert_eq!(biased[0].record.id, "mine");
    }

    #[test]
    fn semantic_hits_merge_dedupes_and_blend_scores() {
        let lexical = rank_memory_records(
            vec![recall_record("a", "旅店二楼有六间客房", 60)],
            "客房",
            None,
            6,
        );
        let make_hit = |id: &str, text: &str, score: f32| MemoryHit {
            record: recall_record(id, text, 50),
            score,
            reason: "语义".into(),
        };
        let merged = merge_semantic_hits(
            lexical,
            vec![
                make_hit("dup", "旅店二楼一共有六间客房", semantic_hit_score(0.92)),
                make_hit("sem", "地窖里藏着三桶麦酒", semantic_hit_score(0.8)),
                make_hit("low", "门口的雪很深", semantic_hit_score(0.1)),
            ],
            6,
        );
        let ids: Vec<&str> = merged.iter().map(|hit| hit.record.id.as_str()).collect();
        assert_eq!(
            ids.iter().filter(|id| **id == "a" || **id == "dup").count(),
            1
        );
        assert!(ids.contains(&"a"), "保留关键词命中的原始记录");
        assert!(ids.contains(&"sem"));
        let a = merged.iter().find(|hit| hit.record.id == "a").expect("a");
        assert!(a.reason.contains("+语义"));
        assert!(merged[0].score >= merged[1].score);
        assert!(merged.iter().all(|hit| hit.score <= 1.0));
    }
