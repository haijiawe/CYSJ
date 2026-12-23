//! Agent 运行支撑：图像后端事实、并发名额与取消/插话守卫。

use std::sync::Arc;

use dimworld_agent::{AgentCancellation, AgentSteer};

use crate::ApiState;
use dimworld_agent::{AgentRunRequest, AgentRuntime};
use crate::QuotaReservation;
use super::*;

pub(crate) fn image_backend_facts(
    image_local: bool,
    image_cloud: bool,
    image_free: bool,
    default: &str,
    image_model: &str,
) -> String {
    let local_text = if image_local { "可用" } else { "未配置" };
    let cloud_text = if image_cloud {
        if image_free {
            "可用（免费云端）"
        } else {
            "可用"
        }
    } else {
        "未配置"
    };
    let free_text = if image_free {
        let model = image_model.trim().to_ascii_lowercase();
        let label = match model.as_str() {
            "sana" | "pollinations/sana" => "Pollinations SANA".to_string(),
            "turbo" | "pollinations/turbo" => "Pollinations Turbo".to_string(),
            "" => "服务端未暴露模型名".to_string(),
            other if other.starts_with("pollinations/") => format!("Pollinations（{other}）"),
            _ => format!("`{}`", image_model.trim()),
        };
        format!(
            "已启用（{label}，无需 API Key；匿名层约 15 秒 1 张，可能带 pollinations.ai 水印，画质有限；仅支持文生图）"
        )
    } else {
        "未启用".to_string()
    };
    let cloud_label = if image_cloud && image_free {
        "免费云端"
    } else {
        "云端"
    };
    let model_text = match (image_cloud, image_model.trim()) {
        (false, _) => "未配置".to_string(),
        (true, "") => "服务端未暴露模型名".to_string(),
        (true, model) if model.starts_with("workbuddy/") => {
            format!("`{model}`（服务端只暴露别名，未提供厂商元数据；不能据此确认具体厂商或底座）")
        }
        (true, model) => {
            format!("`{model}`（服务端只暴露别名；未提供厂商元数据时不要猜厂商或底座）")
        }
    };
    let default_text = match default.trim().to_ascii_lowercase().as_str() {
        "local" => "local（强制本地）",
        "cloud" => "cloud（强制云端）",
        _ => "auto（优先本地，失败回退云端）",
    };
    let actual = match (image_local, image_cloud) {
        (true, true) => match default.trim().to_ascii_lowercase().as_str() {
            "local" => format!("本地优先；也可以显式要求 cloud（当前为{cloud_label}）"),
            "cloud" => format!("{cloud_label}优先；也可以显式要求 local"),
            _ => format!("优先本地，失败回退{cloud_label}"),
        },
        (true, false) => {
            if default.eq_ignore_ascii_case("cloud") {
                "配置默认 cloud，但云端未配置；默认请求会失败，需要显式 local".into()
            } else if default.eq_ignore_ascii_case("local") {
                "当前只有本地可用；云端未配置，默认就是本地".into()
            } else {
                "当前只有本地可用；云端未配置，auto 会直接走本地".into()
            }
        }
        (false, true) => {
            if default.eq_ignore_ascii_case("local") {
                format!(
                    "配置默认 local，但本地未配置；默认请求会失败，需要显式 cloud（当前为{cloud_label}）"
                )
            } else if default.eq_ignore_ascii_case("cloud") {
                format!("当前只有{cloud_label}可用；本地未配置，默认就是云端")
            } else {
                format!("当前只有{cloud_label}可用；本地未配置，auto 会直接走云端")
            }
        }
        (false, false) => "当前没有可用的图像后端".into(),
    };
    format!(
        "图像后端事实（运行时只读，不要改写）：\n\
         - 本地图像后端：{local_text}\n\
         - 云端图像 API：{cloud_text}\n\
         - 云端图像模型：{model_text}\n\
         - 免费云端生图：{free_text}\n\
         - 配置默认：{default_text}\n\
         - 当前实际：{actual}\n\
         用户问生图方式时，先用一句人话说清当前实际可用方式，再说明 auto / local / cloud 的区别；不要把未配置的后端说成可用，也不要只报工具名。用户问“云端用的是什么模型 / 是谁的模型”时，只按上面的“云端图像模型”回答；如果事实里写了“未提供厂商元数据”，就明确说无法确认厂商/底座，不要根据前缀猜。只回答图像模型，不要主动描述或猜测你自己的对话模型、参数规模或版本。用户问“免费生图 / 去哪里搞生图”时，如果免费云端可用就直接说当前已可用；否则告诉用户可以打开 https://pollinations.ai 直接免费生成，或去 https://bigmodel.cn 注册后使用免费的 CogView-3-Flash；也可以提魔搭 ModelScope：网页版 https://modelscope.cn/aigc 可直接免费生成，API-Inference 需要 SDK Token 并绑定阿里云实名，免费但有动态限流，可选 Qwen-Image / FLUX。生成或改图完成后，按 observation.backend 说明本次是本地还是云端出的图；免费云端只支持文生图，image.edit 需要本地或付费云端。\n"
    )
}

pub(crate) fn agent_system_with_image_facts(
    services: &crate::MediaServices,
    user_system: Option<String>,
) -> Option<String> {
    let user_system = user_system.filter(|value| !value.trim().is_empty());
    if services.image.is_none() {
        return user_system.map(|value| value.trim().to_string());
    }
    let facts = image_backend_facts(
        services.image_local,
        services.image_cloud,
        services.image_free,
        &services.image_default,
        &services.image_model,
    );
    Some(match user_system {
        Some(value) => format!("{}\n\n{facts}", value.trim()),
        None => facts,
    })
}

pub(crate) struct PreparedAgentRun {
    pub(crate) runtime: AgentRuntime,
    pub(crate) request: AgentRunRequest,
    pub(crate) run_id: String,
    pub(crate) cancellation: AgentCancellation,
    pub(crate) quota: QuotaReservation,
    /// 同时运行的 Agent 任务名额；随这次运行一起存活，drop 即归还。
    pub(crate) _slot: tokio::sync::OwnedSemaphorePermit,
}

/// 同时运行的 Agent 任务上限（含前台 run/stream/resume 与后台事件/值守）。
/// 默认 8，可用 `DIMWORLD_MAX_CONCURRENT_AGENT_RUNS` 覆盖；测试里默认不设限，
/// 免得并行测试互相排队。名额满了在 `acquire_agent_run_slot` 里排队等待。
fn agent_run_slots() -> &'static Arc<tokio::sync::Semaphore> {
    static SLOTS: std::sync::OnceLock<Arc<tokio::sync::Semaphore>> = std::sync::OnceLock::new();
    SLOTS.get_or_init(|| {
        let configured = std::env::var("DIMWORLD_MAX_CONCURRENT_AGENT_RUNS")
            .ok()
            .and_then(|value| value.trim().parse::<usize>().ok())
            .filter(|value| *value > 0);
        #[cfg(test)]
        let limit = configured.unwrap_or(1024);
        #[cfg(not(test))]
        let limit = configured.unwrap_or(8);
        Arc::new(tokio::sync::Semaphore::new(limit))
    })
}

pub(crate) async fn acquire_agent_run_slot() -> tokio::sync::OwnedSemaphorePermit {
    Arc::clone(agent_run_slots())
        .acquire_owned()
        .await
        .expect("Agent 并发名额信号量不会关闭")
}

pub(crate) struct AgentCancellationGuard {
    state: Arc<ApiState>,
    run_id: String,
}

impl Drop for AgentCancellationGuard {
    fn drop(&mut self) {
        if let Ok(mut registry) = self.state.agent_cancellations.lock() {
            registry.remove(&self.run_id);
        }
    }
}

/// 在运行开始前登记取消令牌。守卫在运行结束（包括错误路径）时移除，
/// 避免进程内注册表无限增长。
pub(crate) fn register_agent_cancellation(
    state: &Arc<ApiState>,
    run_id: &str,
    cancellation: AgentCancellation,
) -> AgentCancellationGuard {
    state
        .agent_cancellations
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(run_id.to_string(), cancellation);
    AgentCancellationGuard {
        state: Arc::clone(state),
        run_id: run_id.to_string(),
    }
}

/// 插话收件箱的守卫：运行结束后把收件箱从注册表摘掉，避免迟到请求
/// 往已经没人读的队列里塞消息。
pub(crate) struct AgentSteerGuard {
    state: Arc<ApiState>,
    run_id: String,
}

impl Drop for AgentSteerGuard {
    fn drop(&mut self) {
        if let Ok(mut registry) = self.state.agent_steers.lock() {
            registry.remove(&self.run_id);
        }
    }
}

pub(crate) fn register_agent_steer(
    state: &Arc<ApiState>,
    run_id: &str,
    steer: AgentSteer,
) -> AgentSteerGuard {
    state
        .agent_steers
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .insert(run_id.to_string(), steer);
    AgentSteerGuard {
        state: Arc::clone(state),
        run_id: run_id.to_string(),
    }
}
