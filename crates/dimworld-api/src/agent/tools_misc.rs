//! 掷骰与浏览器操作工具。

use super::*;

pub(crate) struct DiceRollTool;
#[async_trait]
impl Tool for DiceRollTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec::new(
            "dice.roll",
            "掷骰子。支持多颗、多面，返回每颗点数和总和。",
            json!({
                "type": "object",
                "properties": {
                    "sides": {"type": "integer", "minimum": 2, "maximum": 1000},
                    "count": {"type": "integer", "minimum": 1, "maximum": 20}
                }
            }),
            ToolPermission::Read,
        )
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        let sides = arguments
            .get("sides")
            .and_then(Value::as_u64)
            .unwrap_or(20)
            .clamp(2, 1000);
        let count = arguments
            .get("count")
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .clamp(1, 20) as usize;
        let mut seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|value| value.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        let mut rolls = Vec::with_capacity(count);
        for _ in 0..count {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            rolls.push(seed % sides + 1);
        }
        let total: u64 = rolls.iter().sum();
        Ok(json!({
            "notation": format!("{count}d{sides}"),
            "rolls": rolls,
            "total": total
        }))
    }
}
pub(crate) fn context_character_chat(context: &ToolContext) -> Result<(String, String), ToolError> {
    let character = context
        .actor_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ToolError::InvalidArguments("当前运行没有角色上下文，请从具体角色会话里发起".into())
        })?;
    let chat = context
        .chat_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            ToolError::InvalidArguments("当前运行没有会话上下文，请从具体会话里发起".into())
        })?;
    Ok((character.to_string(), chat.to_string()))
}

pub(crate) fn optional_text_arg(arguments: &Value, key: &str) -> Option<String> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub(crate) fn text_list_arg(
    arguments: &Value,
    key: &str,
) -> Result<Option<Vec<String>>, ToolError> {
    let Some(value) = arguments.get(key) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(Some(Vec::new()));
    }
    let Some(items) = value.as_array() else {
        return Err(ToolError::InvalidArguments(format!(
            "{key} 必须是字符串数组"
        )));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(ToolError::InvalidArguments(format!(
                "{key} 必须是字符串数组"
            )));
        };
        let text = text.trim();
        if !text.is_empty() {
            out.push(text.to_string());
        }
    }
    Ok(Some(out))
}

/// 读取世界书条目。世界名由调用方指定，缺省使用当前世界；只读。
pub(crate) struct BrowserTool {
    pub(crate) state: Arc<ApiState>,
    pub(crate) workspace: Workspace,
    pub(crate) action: &'static str,
}

#[async_trait]
impl Tool for BrowserTool {
    fn spec(&self) -> ToolSpec {
        let (description, schema, permission, capabilities) = match self.action {
            "open" => (
                "在受控的无头 Chrome 中打开网页，返回标题、正文摘要和可交互元素；用户可在 /browser 页面看到同一会话，后续可用 browser.click / browser.type / browser.scroll 继续操作。",
                json!({
                    "type": "object",
                    "properties": {"url": {"type": "string", "description": "要打开的 http/https 地址"}},
                    "required": ["url"]
                }),
                ToolPermission::Read,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "snapshot" => (
                "读取当前无头 Chrome 页面：标题、地址、正文摘要和带 CSS selector 的按钮/链接/输入框。",
                json!({"type": "object", "properties": {}}),
                ToolPermission::Read,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "click" => (
                "点击当前页面中匹配 CSS selector 的元素，返回点击后的地址。",
                json!({
                    "type": "object",
                    "properties": {"selector": {"type": "string", "description": "CSS selector"}},
                    "required": ["selector"]
                }),
                ToolPermission::Write,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "type" => (
                "聚焦 CSS selector 对应的输入框并填入文本；submit=true 时提交所在表单。",
                json!({
                    "type": "object",
                    "properties": {
                        "selector": {"type": "string", "description": "CSS selector"},
                        "text": {"type": "string", "description": "要填入的文本"},
                        "submit": {"type": "boolean", "description": "是否提交表单，默认 false"}
                    },
                    "required": ["selector", "text"]
                }),
                ToolPermission::Write,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "scroll" => (
                "纵向滚动当前页面一屏；dy 为正向下、为负向上，省略时默认向下 600 像素。",
                json!({
                    "type": "object",
                    "properties": {
                        "dy": {"type": "number", "description": "滚动像素，正数向下，负数向上，默认 600"},
                        "x": {"type": "number", "description": "可选，滚轮位置 CSS 像素 X；省略时页面中心"},
                        "y": {"type": "number", "description": "可选，滚轮位置 CSS 像素 Y；省略时页面中心"}
                    }
                }),
                ToolPermission::Read,
                vec![ToolCapability::Network, ToolCapability::Process],
            ),
            "screenshot" => (
                "截取当前页面可视区域，保存到 Agent 工作区；path 省略时自动写入 browser/ 目录。",
                json!({
                    "type": "object",
                    "properties": {"path": {"type": "string", "description": "可选，相对 Agent 工作区的 png 路径"}}
                }),
                ToolPermission::Write,
                vec![
                    ToolCapability::Network,
                    ToolCapability::Process,
                    ToolCapability::Filesystem,
                ],
            ),
            _ => (
                "关闭当前无头 Chrome 浏览器。",
                json!({"type": "object", "properties": {}}),
                ToolPermission::Write,
                vec![ToolCapability::Process],
            ),
        };
        ToolSpec::new(
            format!("browser.{}", self.action),
            description,
            schema,
            permission,
        )
        .with_capabilities(capabilities)
    }

    async fn call(&self, arguments: Value, _context: &ToolContext) -> Result<Value, ToolError> {
        crate::system::require_extension(&self.state, "browser")
            .map_err(|err| ToolError::Failed(err.message().to_string()))?;
        let service = self
            .state
            .services
            .browser
            .as_ref()
            .ok_or_else(|| ToolError::Failed("未配置浏览器自动化".into()))?;
        if self.action != "open" && self.action != "close" {
            guard_browser_current_page(&self.state, service.as_ref(), false).await?;
        }
        let mut request = dimworld_services::BrowserRequest {
            action: self.action.to_string(),
            ..Default::default()
        };
        match self.action {
            "open" => {
                let url = optional_text_arg(&arguments, "url")
                    .ok_or_else(|| ToolError::InvalidArguments("url 不能为空".into()))?;
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(ToolError::InvalidArguments(
                        "browser.open 只接受 http/https 地址".into(),
                    ));
                }
                // 与 web.fetch 共用同一套公网地址校验。这里不继承页面内置
                // 浏览器的本地调试开关：Agent 看到的网页内容不可信，不能
                // 让它借浏览器读取回环、私网或带凭据的地址。
                let parsed = url::Url::parse(&url)
                    .map_err(|error| ToolError::InvalidArguments(format!("无效地址：{error}")))?;
                crate::agent_general::ensure_public_url(&parsed).await?;
                request.url = Some(url);
            }
            "click" | "type" => {
                request.selector = Some(
                    optional_text_arg(&arguments, "selector")
                        .ok_or_else(|| ToolError::InvalidArguments("selector 不能为空".into()))?,
                );
                if self.action == "type" {
                    request.text = Some(
                        optional_text_arg(&arguments, "text")
                            .ok_or_else(|| ToolError::InvalidArguments("text 不能为空".into()))?,
                    );
                    request.submit = arguments
                        .get("submit")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                }
            }
            "scroll" => {
                request.dy = Some(
                    arguments
                        .get("dy")
                        .and_then(Value::as_f64)
                        .filter(|value| value.is_finite() && *value != 0.0)
                        .unwrap_or(600.0),
                );
                if let (Some(x), Some(y)) = (
                    arguments
                        .get("x")
                        .and_then(Value::as_f64)
                        .filter(|value| value.is_finite()),
                    arguments
                        .get("y")
                        .and_then(Value::as_f64)
                        .filter(|value| value.is_finite()),
                ) {
                    request.x = Some(x);
                    request.y = Some(y);
                }
            }
            "screenshot" => {
                let path = if let Some(raw) = optional_text_arg(&arguments, "path") {
                    let path = self.workspace.resolve(&raw, true)?;
                    if path.extension().and_then(|value| value.to_str()) != Some("png") {
                        return Err(ToolError::InvalidArguments(
                            "screenshot 路径必须以 .png 结尾".into(),
                        ));
                    }
                    path
                } else {
                    let dir = self.workspace.root.join("browser");
                    std::fs::create_dir_all(&dir)
                        .map_err(|err| ToolError::Failed(format!("创建截图目录失败: {err}")))?;
                    dir.join(format!("{}.png", uuid::Uuid::new_v4()))
                };
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|err| ToolError::Failed(format!("创建截图目录失败: {err}")))?;
                }
                request.path = Some(path);
            }
            _ => {}
        }
        let result = service
            .run(request)
            .await
            .map_err(|err| ToolError::Failed(err.to_string()))?;
        let mut value = result.value;
        guard_browser_result(&self.state, service.as_ref(), &value, false).await?;
        if self.action == "screenshot" {
            let display = value
                .get("path")
                .and_then(Value::as_str)
                .map(|path| self.workspace.display(std::path::Path::new(path)));
            if let (Some(display), Some(object)) = (display, value.as_object_mut()) {
                object.insert("path".into(), Value::String(display));
            }
        }
        Ok(value)
    }
}
