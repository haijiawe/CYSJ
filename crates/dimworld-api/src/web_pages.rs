//! 静态页面、版本化资源与页面跳转入口。

use super::*;

/// 显式给 `/` 一个 handler：`nest` 之后内层 fallback 不保证生效，
/// 首页由这里读文件，静态资源仍交给 ServeDir。
pub(crate) async fn index_page(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    page_with_versions(&state.web_dir, "index.html", &headers).await
}

pub(crate) async fn backstage_page(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    page_with_versions(&state.web_dir, "backstage.html", &headers).await
}

/// 旧的独立 Agent 入口不再单独成页，统一回到主舞台右侧常驻 Agent。
pub(crate) async fn agent_entry_redirect() -> Redirect {
    Redirect::to("./?agent=1")
}

pub(crate) async fn browser_page(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    page_with_versions(&state.web_dir, "browser.html", &headers).await
}

/// 旧管理台入口只做永久跳转；后台已并入舞台内的 `#admin` 模式。
/// 用相对路径，`router()` 被 nest 到 `/Dimworld/` 时也能回到宿主下的舞台。
pub(crate) async fn legacy_manage_page() -> Redirect {
    Redirect::permanent("./#admin/characters")
}

/// 旧多租户控制台的入口。源码文件保留作历史参考，但运行时不再加载它，
/// 也不让它去请求已经不存在的 `/api/admin/*`。
pub(crate) async fn legacy_admin_page() -> Redirect {
    Redirect::permanent("./#admin/characters")
}

pub(crate) async fn layout_page(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    page_with_versions(&state.web_dir, "ui-layout.html", &headers).await
}

/// 读一个页面，并给里面引用的本地 js/css 拼上 mtime 版本号。
/// 页面响应带 ETag 与 Last-Modified，命中 If-None-Match / If-Modified-Since 时返回 304。
pub(crate) async fn page_with_versions(
    web_dir: &std::path::Path,
    file: &str,
    request_headers: &HeaderMap,
) -> Result<Response, ApiError> {
    let path = web_dir.join(file);
    let html = tokio::fs::read_to_string(&path).await.map_err(|e| {
        ApiError::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("读取 {} 失败: {e}", path.display()),
        )
    })?;
    let modified = tokio::fs::metadata(&path)
        .await
        .ok()
        .and_then(|meta| meta.modified().ok());
    let body = versioned_html(web_dir, &html).await;
    let digest = Sha256::digest(body.as_bytes());
    let etag_hex: String = digest[..12]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let etag = format!("\"{etag_hex}\"");
    let last_modified = modified.map(httpdate::fmt_http_date);
    let not_modified = request_headers
        .get(header::IF_NONE_MATCH)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| etag_matches(value, &etag))
        || (request_headers.get(header::IF_NONE_MATCH).is_none()
            && modified.is_some_and(|modified| {
                request_headers
                    .get(header::IF_MODIFIED_SINCE)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| httpdate::parse_http_date(value).ok())
                    .is_some_and(|since| {
                        modified
                            .duration_since(since)
                            .is_ok_and(|elapsed| elapsed <= std::time::Duration::from_secs(1))
                    })
            }));
    let mut response = if not_modified {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        Html(body).into_response()
    };
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&etag) {
        headers.insert(header::ETAG, value);
    }
    if let Some(value) = last_modified
        && let Ok(value) = HeaderValue::from_str(&value)
    {
        headers.insert(header::LAST_MODIFIED, value);
    }
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-cache"));
    Ok(response)
}

pub(crate) fn etag_matches(header_value: &str, etag: &str) -> bool {
    header_value.split(',').any(|candidate| {
        let candidate = candidate.trim();
        candidate == "*"
            || candidate == etag
            || candidate
                .strip_prefix("W/")
                .is_some_and(|weak| weak == etag)
    })
}

/// 把 `href="assets/app.css"` 改写成 `assets/app.css?v=<mtime 秒>`。
///
/// 前端没有构建步骤，改完 js/css 浏览器还在用旧缓存是最容易自我怀疑的一类
/// 问题：效果不对，却看不出代码有问题。按文件修改时间拼版本号，改完就失效，
/// 不用人记着去改常量。mtime 读不到时原样返回，不加版本不会让页面打不开。
pub(crate) async fn versioned_html(web_dir: &std::path::Path, html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 64);
    let mut rest = html;
    while let Some(at) = rest.find("assets/") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let end = tail
            .find(|c: char| c == '"' || c == '\'' || c == '>' || c == '?' || c.is_whitespace())
            .unwrap_or(tail.len());
        let asset = &tail[..end];
        out.push_str(asset);
        let has_query = tail[end..].starts_with('?');
        if !has_query
            && (asset.ends_with(".js") || asset.ends_with(".css"))
            && let Some(version) = asset_version(web_dir, asset).await
        {
            out.push_str("?v=");
            out.push_str(&version);
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

pub(crate) async fn asset_version(web_dir: &std::path::Path, asset: &str) -> Option<String> {
    let path = web_dir.join(asset.trim_start_matches('/'));
    let modified = tokio::fs::metadata(&path).await.ok()?.modified().ok()?;
    let secs = modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(secs.to_string())
}
