//! 离线情绪标签推断。

use super::*;

/// 离线情绪推断：强特征优先，同一句里命中次数越多分数越高。
/// 这不是语义理解，但能把服务端看到的结果稳定写进消息 `extra`，
/// 避免同一句话在不同客户端得到不同表情。
pub fn infer_emotion(text: &str) -> &'static str {
    const RULES: &[(&str, i32, &[&str])] = &[
        (
            "laugh",
            5,
            &[
                "哈哈",
                "笑死",
                "捧腹",
                "大笑",
                "笑出声",
                "前仰后合",
                "lol",
                "lmao",
                "www",
            ],
        ),
        (
            "smile",
            3,
            &[
                "微笑",
                "笑意",
                "轻笑",
                "嘴角",
                "笑了笑",
                "莞尔",
                "smile",
                "grin",
            ],
        ),
        (
            "shy",
            4,
            &[
                "脸红",
                "害羞",
                "羞红",
                "别过脸",
                "耳根",
                "不好意思",
                "blush",
                "shy",
            ],
        ),
        (
            "sad",
            4,
            &[
                "哭",
                "泪",
                "难过",
                "悲伤",
                "失落",
                "叹",
                "垂下眼",
                "哽咽",
                "抽泣",
                "sad",
                "tear",
                "cry",
            ],
        ),
        (
            "angry",
            4,
            &[
                "怒", "生气", "咬牙", "皱眉", "混蛋", "滚开", "恼火", "气愤", "angry", "mad",
                "furious",
            ],
        ),
        (
            "surprised",
            4,
            &[
                "惊",
                "愣",
                "瞪大",
                "竟然",
                "居然",
                "诧异",
                "震惊",
                "意想不到",
                "surprise",
                "shock",
                "what",
            ],
        ),
        (
            "sleepy",
            4,
            &[
                "困",
                "睡意",
                "打哈欠",
                "哈欠",
                "慵懒",
                "迷迷糊糊",
                "sleepy",
                "yawn",
                "drowsy",
            ],
        ),
        (
            "smug",
            4,
            &[
                "哼", "得意", "挑眉", "玩味", "勾唇", "坏笑", "嗤笑", "smirk", "smug",
            ],
        ),
        (
            "thinking",
            3,
            &[
                "沉吟",
                "沉思",
                "思索",
                "思考",
                "疑惑",
                "歪头",
                "托腮",
                "想了想",
                "大概",
                "也许",
                "hmm",
                "think",
            ],
        ),
        (
            "confused",
            4,
            &[
                "困惑",
                "不解",
                "迷惑",
                "什么意思",
                "搞不懂",
                "confused",
                "puzzled",
            ],
        ),
        (
            "nervous",
            4,
            &[
                "紧张",
                "心跳",
                "手心出汗",
                "不安",
                "局促",
                "nervous",
                "anxious",
            ],
        ),
        (
            "scared",
            4,
            &[
                "害怕",
                "恐惧",
                "发抖",
                "毛骨悚然",
                "不敢",
                "吓",
                "scared",
                "afraid",
                "fearful",
            ],
        ),
        (
            "embarrassed",
            4,
            &["尴尬", "窘迫", "难为情", "社死", "embarrass"],
        ),
        (
            "excited",
            4,
            &[
                "兴奋",
                "激动",
                "迫不及待",
                "眼睛发亮",
                "excited",
                "thrilled",
            ],
        ),
        (
            "affectionate",
            3,
            &[
                "温柔",
                "宠溺",
                "轻声",
                "柔声",
                "亲昵",
                "蹭了蹭",
                "affection",
                "tender",
            ],
        ),
        (
            "pout",
            4,
            &["赌气", "嘟嘴", "撇嘴", "不理你", "pout", "sulk"],
        ),
        (
            "cold",
            4,
            &[
                "冷淡",
                "冷漠",
                "面无表情",
                "漠然",
                "冷冰冰",
                "cold",
                "indifferent",
            ],
        ),
        (
            "worried",
            4,
            &["担心", "忧虑", "发愁", "放心不下", "worried", "concern"],
        ),
        (
            "relieved",
            4,
            &[
                "松了口气",
                "松一口气",
                "安心",
                "放心了",
                "如释重负",
                "relieved",
            ],
        ),
        (
            "bored",
            4,
            &["无聊", "打不起精神", "兴致缺缺", "乏味", "bored"],
        ),
        (
            "playful",
            4,
            &[
                "调皮",
                "恶作剧",
                "眨眨眼",
                "吐舌",
                "坏心眼",
                "playful",
                "tease",
            ],
        ),
        (
            "touched",
            4,
            &[
                "感动",
                "鼻子一酸",
                "眼眶发热",
                "心头一暖",
                "touched",
                "moved",
            ],
        ),
        (
            "determined",
            4,
            &[
                "坚定",
                "下定决心",
                "咬紧牙",
                "绝不退缩",
                "determined",
                "resolved",
            ],
        ),
        ("angry", 2, &["闭嘴", "少来", "别碰", "可恶"]),
        ("sad", 2, &["对不起", "抱歉", "遗憾"]),
        ("smile", 1, &["谢谢", "欢迎", "很高兴", "喜欢"]),
    ];
    let value = text.to_lowercase();
    if value.trim().is_empty() {
        return "neutral";
    }
    let mut best = "neutral";
    let mut best_score = 0.0;
    for (emotion, weight, needles) in RULES {
        let hits: usize = needles
            .iter()
            .map(|needle| value.matches(needle).count())
            .sum();
        if hits == 0 {
            continue;
        }
        let score = f64::from(*weight) + (hits.saturating_sub(1).min(2) as f64) * 0.5;
        if score > best_score {
            best = emotion;
            best_score = score;
        }
    }
    best
}
