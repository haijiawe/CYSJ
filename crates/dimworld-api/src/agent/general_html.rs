//! 搜索结果解析与 HTML 清洗。

use super::*;

pub(super) fn parse_rss_results(body: &str) -> Vec<Value> {
    let mut output = Vec::new();
    for item in rss_item_re().captures_iter(body) {
        let block = &item[1];
        let title = rss_field(block, rss_title_re());
        let link = rss_field(block, rss_link_re());
        let description = rss_field(block, rss_description_re());
        if title.is_empty() || link.is_empty() {
            continue;
        }
        output.push(json!({
            "title": title,
            "url": link,
            "snippet": description,
        }));
    }
    output
}

pub(super) fn parse_sogou_results(body: &str) -> Vec<Value> {
    let mut output = Vec::new();
    for capture in sogou_result_re().captures_iter(body) {
        let href = decode_entities(&capture[1]);
        let title = clean_markup(&capture[2]);
        let Some(url) = resolve_sogou_link(&href) else {
            continue;
        };
        if title.is_empty() {
            continue;
        }
        if is_sogou_internal(&url)
            || output
                .iter()
                .any(|item: &Value| item["url"] == url || item["title"] == title)
        {
            continue;
        }
        let tail_start = capture.get(0).map(|value| value.end()).unwrap_or_default();
        let tail_end = body.len().min(tail_start.saturating_add(1800));
        let tail = body.get(tail_start..tail_end).unwrap_or_default();
        let snippet = sogou_snippet_re()
            .captures(tail)
            .map(|value| clean_markup(&value[1]))
            .unwrap_or_default();
        output.push(json!({
            "title": title,
            "url": url,
            "snippet": snippet,
        }));
    }
    output
}

pub(super) fn is_sogou_internal(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    let host = parsed.host_str().unwrap_or_default();
    let path = parsed.path();
    (host == "m.sogou.com" && path.contains("searchList.jsp"))
        || (host == "www.sogou.com" && path.starts_with("/web"))
}

pub(super) fn resolve_sogou_link(href: &str) -> Option<String> {
    let base = Url::parse("https://www.sogou.com/web/").ok()?;
    let parsed = base.join(href).ok()?;
    let target = parsed
        .query_pairs()
        .find(|(key, _)| key == "url")
        .map(|(_, value)| value.into_owned())
        .or_else(|| {
            let index = href.find("url=")?;
            let value = href[index + 4..].split('&').next().unwrap_or_default();
            url::form_urlencoded::parse(format!("url={value}").as_bytes())
                .find(|(key, _)| key == "url")
                .map(|(_, value)| value.into_owned())
        });
    let target = target.or_else(|| {
        (parsed.scheme() == "http" || parsed.scheme() == "https").then(|| parsed.to_string())
    })?;
    let target = Url::parse(&target).ok()?;
    if target.scheme() != "http" && target.scheme() != "https" {
        return None;
    }
    Some(target.to_string())
}

pub(super) fn is_cjk_query(query: &str) -> bool {
    query.chars().any(|value| {
        matches!(
            value,
            '\u{3400}'..='\u{4dbf}'
                | '\u{4e00}'..='\u{9fff}'
                | '\u{f900}'..='\u{faff}'
                | '\u{3040}'..='\u{30ff}'
                | '\u{ac00}'..='\u{d7af}'
        )
    })
}

pub(super) fn sogou_result_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(
            r#"(?is)<a[^>]+href="([^"]+)"[^>]*>[\s\S]{0,1200}?<span[^>]*class="[^"]*title__titleText[^"]*"[^>]*>(.*?)</span>"#,
        )
        .expect("Sogou result regex")
    })
}

pub(super) fn sogou_snippet_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r#"(?is)class="[^"]*text__saText[^"]*"[^>]*>(.*?)</div>"#)
            .expect("Sogou snippet regex")
    })
}

pub(super) fn rss_field(block: &str, regex: &Regex) -> String {
    regex
        .captures(block)
        .map(|capture| clean_markup(&capture[1]))
        .unwrap_or_default()
}

pub(super) fn clean_markup(raw: &str) -> String {
    let value = raw.trim();
    let value = value
        .strip_prefix("<![CDATA[")
        .and_then(|inner| inner.strip_suffix("]]>"))
        .unwrap_or(value);
    html_to_text(value)
}

pub(super) fn rss_item_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?is)<item>(.*?)</item>").expect("RSS item regex"))
}

pub(super) fn rss_title_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?is)<title>(.*?)</title>").expect("RSS title regex"))
}

pub(super) fn rss_link_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?is)<link>(.*?)</link>").expect("RSS link regex"))
}

pub(super) fn rss_description_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r"(?is)<description>(.*?)</description>").expect("RSS description regex")
    })
}

pub(super) fn html_to_text(html: &str) -> String {
    let without_scripts = html_script_re().replace_all(html, " ");
    let with_breaks = html_break_re().replace_all(&without_scripts, "\n");
    let without_tags = html_tag_re().replace_all(&with_breaks, "");
    let decoded = decode_entities(&without_tags);
    let mut lines = Vec::new();
    for line in decoded.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            if !lines.last().is_some_and(|value: &String| value.is_empty()) {
                lines.push(String::new());
            }
        } else {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_string()
}

pub(super) fn decode_entities(input: &str) -> String {
    html_entity_re()
        .replace_all(input, |capture: &regex::Captures| {
            let body = &capture[1];
            match body {
                "amp" => "&".into(),
                "lt" => "<".into(),
                "gt" => ">".into(),
                "quot" => "\"".into(),
                "apos" | "#39" => "'".into(),
                "nbsp" => " ".into(),
                _ => {
                    let code = if let Some(hex) =
                        body.strip_prefix("#x").or_else(|| body.strip_prefix("#X"))
                    {
                        u32::from_str_radix(hex, 16).ok()
                    } else if let Some(decimal) = body.strip_prefix('#') {
                        decimal.parse::<u32>().ok()
                    } else {
                        None
                    };
                    code.and_then(char::from_u32)
                        .map(|value| value.to_string())
                        .unwrap_or_else(|| capture[0].to_string())
                }
            }
        })
        .to_string()
}

pub(super) fn html_script_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r"(?is)<(script|style)[^>]*>.*?</(script|style)>").expect("HTML script regex")
    })
}

pub(super) fn html_break_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| {
        Regex::new(r"(?is)<(br|/p|/div|/li|/h[1-6]|/tr)[^>]*>").expect("HTML break regex")
    })
}

pub(super) fn html_tag_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"(?is)<[^>]+>").expect("HTML tag regex"))
}

pub(super) fn html_entity_re() -> &'static Regex {
    static CELL: OnceLock<Regex> = OnceLock::new();
    CELL.get_or_init(|| Regex::new(r"&(#x?[0-9A-Fa-f]+|[a-zA-Z]+);").expect("HTML entity regex"))
}
