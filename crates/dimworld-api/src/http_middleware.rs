//! HTTP 安全中间件、CORS、鉴权、维护闸与请求辅助。

use super::*;

/// 静态目录里可能同时放着前端源码（`.ts` 等），只应作为构建输入，
/// 不允许浏览器直接下载；命中源码扩展名时按不存在处理。
pub(crate) fn is_source_asset_path(path: &str) -> bool {
    if path.starts_with("/api/") || path.starts_with("/media/") {
        return false;
    }
    let decoded = percent_decode_path(path).to_ascii_lowercase();
    let name = decoded
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("");
    [".ts", ".tsx", ".mts", ".cts"]
        .iter()
        .any(|ext| name.ends_with(ext))
}

/// 对静态路径做一次完整的 `%XX` 解码，供源码扩展名判断使用；
/// 非法序列按原样保留，非 UTF-8 字节用替换字符兜底。
pub(crate) fn percent_decode_path(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let high = (bytes[index + 1] as char).to_digit(16);
            let low = (bytes[index + 2] as char).to_digit(16);
            if let (Some(high), Some(low)) = (high, low) {
                out.push(((high << 4) | low) as u8);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) async fn reject_source_files(request: Request, next: Next) -> Response {
    if is_source_asset_path(request.uri().path()) {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    next.run(request).await
}

/// 静态资源缓存策略：
/// - 带 `?v=` 版本参数的前端资源可以长期强缓存；
/// - 其余静态文件和页面每次都向服务端校验（配合 Last-Modified / ETag 走 304），
///   这样动态 import 没有版本串也不会读到旧 bundle；
/// - `/api/`、`/media/` 不套用静态缓存，保留各自语义（SSE、鉴权、媒体数据）。
pub(crate) async fn cache_headers(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let versioned = request
        .uri()
        .query()
        .is_some_and(|query| query.split('&').any(|pair| pair.starts_with("v=")));
    let mut response = next.run(request).await;
    if path.starts_with("/api/") || path.starts_with("/media/") {
        return response;
    }
    let cache = if versioned && path.starts_with("/assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    response
        .headers_mut()
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static(cache));
    response
}

/// 给所有响应补一组不改变功能的安全头。
///
/// 页面脚本已经全部外置到同源文件，因此正式页面加 `script-src 'self'`；
/// `ui-layout.html` 是保留的三栏设计原型，仍带内联脚本，只为它保留
/// `'unsafe-inline'`，避免原型页失效。样式和 blob 媒体仍需内联，所以
/// 这里不写 `default-src`，只补脚本兜底和既有的点击劫持、MIME 嗅探、
/// 跨站 referrer、危险插件能力限制。`frame-ancestors 'self'` 与
/// `X-Frame-Options: SAMEORIGIN` 同时保留，兼容老浏览器，也让
/// `/browser?embed=1` 仍能同源嵌入。
pub(crate) async fn security_headers(request: Request, next: Next) -> Response {
    let layout_prototype = request.uri().path() == "/ui-layout.html";
    let mut response = next.run(request).await;
    let csp = if layout_prototype {
        "frame-ancestors 'self'; object-src 'none'; base-uri 'self'; script-src 'self' 'unsafe-inline'"
    } else {
        "frame-ancestors 'self'; object-src 'none'; base-uri 'self'; script-src 'self'"
    };
    let headers = response.headers_mut();
    for (name, value) in [
        ("x-content-type-options", "nosniff"),
        ("x-frame-options", "SAMEORIGIN"),
        ("referrer-policy", "strict-origin-when-cross-origin"),
        (
            "permissions-policy",
            "camera=(self), microphone=(self), geolocation=()",
        ),
        ("content-security-policy", csp),
    ] {
        headers
            .entry(HeaderName::from_static(name))
            .or_insert(HeaderValue::from_static(value));
    }
    response
}

/// 跨域策略：没配白名单就一条 CORS 头都不发（同源页面照常用），
/// 配了才放行那几个来源，并且只放 API 需要的头和动作。
pub(crate) fn build_cors(origins: &[HeaderValue]) -> CorsLayer {
    if origins.is_empty() {
        return CorsLayer::new();
    }
    CorsLayer::new()
        .allow_origin(origins.to_vec())
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            HeaderName::from_static("x-dimworld-token"),
        ])
}

/// 把 `--cors-origin http://localhost:5173` 这类字符串解析成白名单。
/// 解析不了的跳过并告警：一个写错的来源不该让整个服务起不来。
pub fn parse_cors_origins(origins: &[String]) -> Vec<HeaderValue> {
    origins
        .iter()
        .filter_map(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return None;
            }
            match HeaderValue::from_str(trimmed) {
                Ok(value) => Some(value),
                Err(_) => {
                    tracing::warn!(origin = trimmed, "忽略无法解析的 CORS 来源");
                    None
                }
            }
        })
        .collect()
}

/// 整库维护闸：除了正在执行的备份恢复，所有 API 请求先拿读锁。
///
/// 恢复接口自己拿写锁，所以这里必须跳过它，否则会自己等自己。普通请求
/// 从进入 handler 到响应体被读完都持读锁；SSE 生成在 handler 返回后仍由
/// 响应体继续持有读锁。
pub(crate) async fn maintenance_gate(
    State(state): State<Arc<ApiState>>,
    req: Request,
    next: Next,
) -> Response {
    if is_restore_request(&req) || req.uri().path() == "/api/health" {
        return next.run(req).await;
    }
    let guard = Arc::clone(&state.maintenance).read_owned().await;
    let response = next.run(req).await;
    // 把读锁挂到响应体上：SSE 生成会在 handler 返回后继续跑，只有等响应体
    // 被客户端读完/断开，恢复才能拿到写锁。只守 handler 会留下一个空窗。
    let (parts, body) = response.into_parts();
    let body = axum::body::Body::from_stream(body.into_data_stream().map(move |chunk| {
        let _hold = &guard;
        chunk
    }));
    Response::from_parts(parts, body)
}

pub(crate) fn is_restore_request(req: &Request) -> bool {
    req.method() == Method::POST
        && req.uri().path().starts_with("/api/backups/")
        && req.uri().path().ends_with("/restore")
}

/// 配了令牌才校验的中间件。
///
/// 拦 `/api/*` 和 `/media/*`：健康检查放过（探活不该先配凭据），静态页面
/// 也放过（页面得先加载出来，才谈得上输入令牌）。`/media` 单独挂了这层。
pub(crate) async fn require_token(
    State(state): State<Arc<ApiState>>,
    req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path();
    let protected = path.starts_with("/api/") || path == "/media" || path.starts_with("/media/");
    let Some(expected) = state.auth_token.as_deref() else {
        // 无令牌模式只防 DNS rebinding：恶意网页把自己的域名解析到 127.0.0.1 后，
        // 浏览器发出的请求 Host 是那个域名。这里拒绝域名 Host，放行空 Host、
        // localhost / 回环地址和 IP 字面量（局域网用 IP 直连不受影响）。
        if protected && path != "/api/health" {
            let host = req
                .headers()
                .get(header::HOST)
                .and_then(|v| v.to_str().ok());
            if !host_allowed_without_token(host) {
                return ApiError::new(
                    StatusCode::FORBIDDEN,
                    "Host 不在允许范围；跨域名访问请先配置访问令牌",
                )
                .into_response();
            }
        }
        return next.run(req).await;
    };
    if !protected || path == "/api/health" {
        return next.run(req).await;
    }
    let bearer = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    let header_token = req
        .headers()
        .get("x-dimworld-token")
        .and_then(|v| v.to_str().ok());
    // 头像这类 <img src> 没法带自定义头，只认查询串里的令牌。
    // 也只在 GET 上收，避免写操作把令牌落在 URL 记录里。
    let query_token = (req.method() == Method::GET)
        .then(|| query_param(req.uri().query(), "token"))
        .flatten();
    match bearer.or(header_token).or(query_token.as_deref()) {
        Some(token) if constant_time_eq(token.as_bytes(), expected.as_bytes()) => {
            next.run(req).await
        }
        _ => ApiError::new(StatusCode::UNAUTHORIZED, "需要访问令牌").into_response(),
    }
}

/// 无令牌模式下判断 Host 是否可放行：空、localhost、回环地址或 IP 字面量放行；
/// 普通域名（DNS rebinding 的典型特征）拒绝。
pub(crate) fn host_allowed_without_token(host_header: Option<&str>) -> bool {
    let Some(raw) = host_header else {
        return true;
    };
    let host = raw.trim();
    if host.is_empty() {
        return true;
    }
    let hostname = if let Some(rest) = host.strip_prefix('[') {
        match rest.split_once(']') {
            Some((inner, _)) => inner,
            None => return false,
        }
    } else {
        match host.rsplit_once(':') {
            Some((name, port)) if port.chars().all(|ch| ch.is_ascii_digit()) => name,
            _ => host,
        }
    };
    let lower = hostname.to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") || lower == "::1" {
        return true;
    }
    lower.parse::<std::net::IpAddr>().is_ok()
}

/// 避免按字节短路比较访问令牌；长度不同也走完整循环。
pub(crate) fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    let mut difference = left.len() ^ right.len();
    let length = left.len().max(right.len());
    for index in 0..length {
        let left_byte = left.get(index).copied().unwrap_or(0);
        let right_byte = right.get(index).copied().unwrap_or(0);
        difference |= (left_byte ^ right_byte) as usize;
    }
    difference == 0
}

/// 从 `a=1&b=2` 里取一个值，只处理 `%XX` 与 `+`，够 `?token=` 用。
pub(crate) fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    for pair in query?.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name != key {
            continue;
        }
        let bytes = value.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut index = 0;
        while index < bytes.len() {
            match bytes[index] {
                b'%' if index + 2 < bytes.len() => {
                    let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).ok();
                    match hex.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
                        Some(byte) => {
                            out.push(byte);
                            index += 3;
                        }
                        None => {
                            out.push(bytes[index]);
                            index += 1;
                        }
                    }
                }
                b'+' => {
                    out.push(b' ');
                    index += 1;
                }
                byte => {
                    out.push(byte);
                    index += 1;
                }
            }
        }
        return Some(String::from_utf8_lossy(&out).into_owned());
    }
    None
}
