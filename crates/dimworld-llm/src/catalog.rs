//! 公共模型目录兜底：当用户自己的网关 `/models` 不返回上下文窗口时，从
//! OpenRouter 和 models.dev 的公开目录读取同名模型的 `context_length / limit.context`。
//!
//! 只在启动时、上游 `/models` 没有给出窗口时调用；匹配按“去掉厂商前缀和标点后的
//! 模型名”精确匹配。公开目录里同一模型会有多个第三方部署，取出现次数最多的窗口
//! （并列取小），避免被个别小上下文渠道带偏。

use std::time::Duration;

use serde_json::Value;

const OPENROUTER_MODELS_URL: &str = "https://openrouter.ai/api/v1/models";
const MODELS_DEV_URL: &str = "https://models.dev/api.json";
const MIN_CONTEXT: usize = 8_000;
const MAX_CONTEXT: usize = 4_194_304;

fn normalize_model_id(id: &str) -> String {
    let core = id
        .trim()
        .trim_start_matches('~')
        .rsplit('/')
        .next()
        .unwrap_or(id);
    // `:batch`、`:free`、`:tee` 是同一模型的不同计费/部署变体，按同一模型名匹配。
    let core = core.split(':').next().unwrap_or(core);
    core.chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

fn valid_window(value: Option<u64>) -> Option<usize> {
    let value = value? as usize;
    (MIN_CONTEXT..=MAX_CONTEXT).contains(&value).then_some(value)
}

/// OpenRouter 的 `/api/v1/models`：`data[].id` + `context_length` /
/// `top_provider.context_length`。
pub fn context_from_openrouter(value: &Value, model_id: &str) -> Option<usize> {
    let wanted = normalize_model_id(model_id);
    if wanted.is_empty() {
        return None;
    }
    let mut best: Option<usize> = None;
    for row in value.get("data").and_then(Value::as_array)? {
        let Some(id) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        if normalize_model_id(id) != wanted {
            continue;
        }
        let window = valid_window(row.get("context_length").and_then(Value::as_u64)).or_else(|| {
            valid_window(
                row.pointer("/top_provider/context_length")
                    .and_then(Value::as_u64),
            )
        });
        if let Some(window) = window {
            best = Some(best.map_or(window, |current| current.min(window)));
        }
    }
    best
}

/// models.dev 的 `/api.json`：`{ provider: { models: { id: { limit: { context } } } } }`。
pub fn context_from_models_dev(value: &Value, model_id: &str) -> Option<usize> {
    let wanted = normalize_model_id(model_id);
    if wanted.is_empty() {
        return None;
    }
    let mut counts: std::collections::BTreeMap<usize, usize> = std::collections::BTreeMap::new();
    let providers = value.as_object()?;
    for provider in providers.values() {
        let Some(models) = provider.get("models").and_then(Value::as_object) else {
            continue;
        };
        for (key, row) in models {
            let id = row
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or(key.as_str());
            if normalize_model_id(id) != wanted {
                continue;
            }
            if let Some(window) = valid_window(row.pointer("/limit/context").and_then(Value::as_u64)) {
                *counts.entry(window).or_default() += 1;
            }
        }
    }
    // 出现次数最多的窗口；并列时取较小值，保持保守。
    counts
        .into_iter()
        .max_by(|(window_a, count_a), (window_b, count_b)| {
            count_a.cmp(count_b).then(window_b.cmp(window_a))
        })
        .map(|(window, _)| window)
}

/// 依次尝试 OpenRouter、models.dev。网络失败或目录没有该模型时返回 `None`，
/// 调用方继续走模型族推断和保守回退。
pub async fn discover_public_context_window(model_id: &str) -> Option<(usize, &'static str)> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(15))
        .user_agent("CYSJ/1.0")
        .build()
        .ok()?;

    if let Ok(response) = client.get(OPENROUTER_MODELS_URL).send().await {
        if response.status().is_success() {
            if let Ok(value) = response.json::<Value>().await {
                if let Some(window) = context_from_openrouter(&value, model_id) {
                    return Some((window, "openrouter"));
                }
            }
        }
    }

    if let Ok(response) = client.get(MODELS_DEV_URL).send().await {
        if response.status().is_success() {
            if let Ok(value) = response.json::<Value>().await {
                if let Some(window) = context_from_models_dev(&value, model_id) {
                    return Some((window, "models.dev"));
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalize_ignores_vendor_prefix_separators_and_variant_suffix() {
        assert_eq!(
            normalize_model_id("workbuddy-ai/deepseek-v4.1-flash"),
            "deepseekv41flash"
        );
        assert_eq!(
            normalize_model_id("deepseek/deepseek-v4.1-flash:batch"),
            "deepseekv41flash"
        );
        assert_eq!(
            normalize_model_id("~deepseek/deepseek-v4-1-flash"),
            "deepseekv41flash"
        );
    }

    #[test]
    fn openrouter_extracts_context_and_ignores_invalid_windows() {
        let catalog = json!({
            "data": [
                {
                    "id": "deepseek/deepseek-v4.1-flash",
                    "context_length": 1048576
                },
                {
                    "id": "qwen/qwen3.8-max",
                    "context_length": 1000000,
                    "top_provider": { "context_length": 262144 }
                },
                {
                    "id": "openai/gpt-5.6",
                    "context_length": 400000
                },
                {
                    "id": "broken/model",
                    "context_length": 100
                }
            ]
        });
        assert_eq!(
            context_from_openrouter(&catalog, "workbuddy-ai/deepseek-v4.1-flash"),
            Some(1_048_576)
        );
        assert_eq!(
            context_from_openrouter(&catalog, "qwen3.8-max"),
            Some(1_000_000)
        );
        assert_eq!(
            context_from_openrouter(&catalog, "gpt-5.6"),
            Some(400_000)
        );
        assert_eq!(context_from_openrouter(&catalog, "broken/model"), None);
        assert_eq!(context_from_openrouter(&catalog, "unknown/model"), None);
    }

    #[test]
    fn models_dev_extracts_limit_context_across_providers() {
        let catalog = json!({
            "venice": {
                "models": {
                    "deepseek-v4-1-flash": {
                        "id": "deepseek-v4-1-flash",
                        "limit": { "context": 1000000, "output": 128000 }
                    }
                }
            },
            "other-router": {
                "models": {
                    "DeepSeek-V4.1-Flash": {
                        "id": "DeepSeek-V4.1-Flash",
                        "limit": { "context": 262144, "output": 128000 }
                    }
                }
            },
            "openrouter": {
                "models": {
                    "kimi-k3": {
                        "id": "kimi-k3",
                        "limit": { "context": 1048576, "output": 128000 }
                    }
                }
            }
        });
        // 两个渠道窗口不同：出现次数并列取小（保守），而不是取异常大的值。
        assert_eq!(
            context_from_models_dev(&catalog, "workbuddy-ai/deepseek-v4.1-flash"),
            Some(262_144)
        );
        assert_eq!(
            context_from_models_dev(&catalog, "moonshotai/kimi-k3"),
            Some(1_048_576)
        );
        assert_eq!(
            context_from_models_dev(&catalog, "deepseek-v3"),
            None
        );
    }

    #[tokio::test]
    #[ignore = "需要外网：手动验证公共目录可达性"]
    async fn live_public_catalog_returns_current_cloud_model_window() {
        let (window, source) = discover_public_context_window("workbuddy-ai/deepseek-v4.1-flash")
            .await
            .expect("public catalog should know deepseek-v4.1-flash");
        assert!((window, source).0 >= 1_000_000);
    }
}