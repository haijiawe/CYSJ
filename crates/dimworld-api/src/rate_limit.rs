//! API 限额配置与进程内固定窗口限流。

use super::*;

#[derive(Debug, Clone, Default)]
pub struct ApiLimits {
    /// 按 UTC 天累计的成功生成 prompt+completion token 上限；0/None 关闭。
    pub daily_token_limit: Option<u64>,
    /// 每 token（取不到时按来源）每分钟允许的 API 请求数；0/None 关闭。
    pub rate_limit_per_minute: Option<u32>,
}

impl ApiLimits {
    pub fn daily_token_limit(limit: u64) -> Self {
        Self {
            daily_token_limit: (limit > 0).then_some(limit),
            rate_limit_per_minute: None,
        }
    }

    pub fn with_rate_limit_per_minute(mut self, limit: u32) -> Self {
        self.rate_limit_per_minute = (limit > 0).then_some(limit);
        self
    }
}

#[derive(Debug)]
struct RateWindow {
    started: Instant,
    hits: u32,
}

/// 进程内固定窗口限流。只保护 HTTP 入口，不替代上游配额；
/// 多进程部署时每个进程各自计数，若要全局额度应在反向代理层再做一层。
#[derive(Debug)]
pub(crate) struct RateLimiter {
    limit: u32,
    windows: Mutex<HashMap<String, RateWindow>>,
}

impl RateLimiter {
    pub(crate) fn new(limit: u32) -> Option<Arc<Self>> {
        (limit > 0).then(|| {
            Arc::new(Self {
                limit,
                windows: Mutex::new(HashMap::new()),
            })
        })
    }

    fn allow(&self, key: &str) -> bool {
        let now = Instant::now();
        // 限流窗口是纯统计，锁中毒也照旧计数：宁可继续限流，不要因为一次 panic 把请求全放过去。
        let mut windows = self.windows.lock().unwrap_or_else(|err| err.into_inner());
        if windows.len() > 10_000 {
            windows.retain(|_, window| now.duration_since(window.started).as_secs() < 60);
        }
        let window = windows.entry(key.to_string()).or_insert(RateWindow {
            started: now,
            hits: 0,
        });
        if now.duration_since(window.started).as_secs() >= 60 {
            window.started = now;
            window.hits = 0;
        }
        if window.hits >= self.limit {
            return false;
        }
        window.hits += 1;
        true
    }
}

fn rate_limit_key(request: &Request) -> String {
    let authorization = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim())
        .and_then(|value| {
            value
                .strip_prefix("Bearer ")
                .or_else(|| value.strip_prefix("bearer "))
        });
    let header_token = request
        .headers()
        .get("x-dimworld-token")
        .and_then(|value| value.to_str().ok());
    let query_token =
        crate::http_middleware::query_token_allowed(request.method(), request.uri().path())
            .then(|| {
                request.uri().query().and_then(|query| {
                    query.split('&').find_map(|pair| {
                        let (key, value) = pair.split_once('=')?;
                        (key == "token").then_some(value)
                    })
                })
            })
            .flatten();
    if let Some(token) = authorization.or(header_token).or(query_token) {
        return format!("token:{token}");
    }
    // 未带令牌的请求仍会被 require_token 拒绝；这里单独计数，避免匿名请求
    // 把某个真实 token 的窗口打满。
    let peer = request
        .headers()
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("anonymous");
    format!("peer:{peer}")
}

pub(crate) async fn rate_limit(
    limiter: Arc<RateLimiter>,
    request: Request,
    next: Next,
) -> Response {
    // 探活不能被限流：负载均衡/容器健康检查频率高，429 会被当成实例不健康。
    if request.uri().path() == "/api/health" {
        return next.run(request).await;
    }
    if !limiter.allow(&rate_limit_key(&request)) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, "60")],
            Json(json!({"error": "请求过于频繁，请稍后再试"})),
        )
            .into_response();
    }
    next.run(request).await
}
