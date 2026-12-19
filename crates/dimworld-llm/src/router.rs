// 从 lib.rs 拆出：服务商路由与回退游标。
// 代码原样搬移；顶层条目与跨模块用到的字段放宽到 crate 内可见。

use super::*;

/// 按模型 id 的第一段路由到不同服务商。
///
/// 约定：`<provider>/<model>` 命中已注册服务商时，只把 `<model>` 交给该服务商；
/// 没有命中时整串交给默认服务商。这样既兼容现有网关把 `provider/model`
/// 直接当模型名的行为，也能让用户新增的服务商真正走自己的 Base URL。
pub struct ProviderRouter {
    default: RwLock<Arc<dyn ModelPort>>,
    routes: RwLock<BTreeMap<String, Arc<dyn ModelPort>>>,
    catalogs: RwLock<BTreeMap<String, Vec<ModelCatalogEntry>>>,
    /// 备用模型链，按顺序尝试。只在主模型还没吐出第一个 delta 时切换；
    /// 已经出字再换会重放半句话，比报错更伤体验。
    fallbacks: RwLock<Vec<String>>,
}

impl ProviderRouter {
    pub fn new(default: Arc<dyn ModelPort>) -> Self {
        Self {
            default: RwLock::new(default),
            routes: RwLock::new(BTreeMap::new()),
            catalogs: RwLock::new(BTreeMap::new()),
            fallbacks: RwLock::new(Vec::new()),
        }
    }

    /// 设置备用模型链（`provider/model` 形式）。最多保留 4 个，去空去重。
    pub fn set_fallbacks(&self, models: Vec<String>) {
        let mut cleaned: Vec<String> = Vec::new();
        for model in models {
            let model = model.trim().to_string();
            if model.is_empty() || cleaned.contains(&model) {
                continue;
            }
            cleaned.push(model);
            if cleaned.len() >= 4 {
                break;
            }
        }
        if let Ok(mut guard) = self.fallbacks.write() {
            *guard = cleaned;
        }
    }

    pub fn fallbacks(&self) -> Vec<String> {
        self.fallbacks
            .read()
            .map(|models| models.clone())
            .unwrap_or_default()
    }

    /// 换掉默认网关。设置页把「内置网关」改成自己的地址后，无前缀模型马
    /// 上走新地址，不用重启。
    pub fn set_default(&self, port: Arc<dyn ModelPort>) {
        match self.default.write() {
            Ok(mut slot) => *slot = port,
            Err(err) => *err.into_inner() = port,
        }
    }

    fn default_port(&self) -> Arc<dyn ModelPort> {
        match self.default.read() {
            Ok(port) => Arc::clone(&port),
            Err(err) => Arc::clone(&err.into_inner()),
        }
    }

    pub fn install(&self, id: impl Into<String>, port: Arc<dyn ModelPort>) {
        if let Ok(mut routes) = self.routes.write() {
            routes.insert(id.into(), port);
        }
    }

    /// 保存服务商自己声明的模型目录；目录存在时不再向上游请求，避免
    /// 每次打开模型菜单都打一次 `/models`。
    pub fn install_catalog(&self, id: impl Into<String>, models: Vec<ModelCatalogEntry>) {
        if let Ok(mut catalogs) = self.catalogs.write() {
            catalogs.insert(id.into(), models);
        }
    }

    pub fn remove(&self, id: &str) {
        if let Ok(mut routes) = self.routes.write() {
            routes.remove(id);
        }
        if let Ok(mut catalogs) = self.catalogs.write() {
            catalogs.remove(id);
        }
    }

    pub fn route_ids(&self) -> Vec<String> {
        self.routes
            .read()
            .map(|routes| routes.keys().cloned().collect())
            .unwrap_or_default()
    }

    pub fn has_route(&self, id: &str) -> bool {
        self.routes
            .read()
            .map(|routes| routes.contains_key(id))
            .unwrap_or(false)
    }

    fn port_for(&self, model: &str) -> (Arc<dyn ModelPort>, String) {
        let Some((provider, rest)) = model.split_once('/') else {
            return (self.default_port(), model.to_string());
        };
        if rest.trim().is_empty() {
            return (self.default_port(), model.to_string());
        }
        let port = self
            .routes
            .read()
            .ok()
            .and_then(|routes| routes.get(provider).cloned());
        match port {
            Some(port) => (port, rest.to_string()),
            None => (self.default_port(), model.to_string()),
        }
    }
}

pub(crate) struct FallbackCursor {
    pub(crate) stream: ChatStream,
    pub(crate) remaining: Vec<(Arc<dyn ModelPort>, String)>,
    pub(crate) request: ChatRequest,
    pub(crate) emitted: bool,
}

#[async_trait]
impl ModelPort for ProviderRouter {
    async fn stream_chat(&self, request: ChatRequest) -> Result<ChatStream, LlmError> {
        let primary = self.port_for(&request.model);
        let mut targets: Vec<(Arc<dyn ModelPort>, String)> = vec![primary.clone()];
        let mut labels = vec![request.model.clone()];
        for fallback in self.fallbacks() {
            if fallback == request.model {
                continue;
            }
            let (port, model) = self.port_for(&fallback);
            if targets.iter().any(|(_, existing)| existing == &model) {
                continue;
            }
            targets.push((port, model));
            labels.push(fallback);
        }

        let mut last_error: Option<LlmError> = None;
        let mut chosen: Option<(ChatStream, usize)> = None;
        for index in 0..targets.len() {
            let (port, model) = targets[index].clone();
            let mut attempt = request.clone();
            attempt.model = model;
            match port.stream_chat(attempt).await {
                Ok(stream) => {
                    chosen = Some((stream, index));
                    break;
                }
                Err(err) => {
                    tracing::warn!(
                        model = %labels[index],
                        error = %err,
                        "模型不可用，尝试备用"
                    );
                    last_error = Some(err);
                }
            }
        }
        let Some((stream, index)) = chosen else {
            return Err(last_error.unwrap_or_else(|| LlmError::Stream("没有可用模型".into())));
        };
        let remaining: Vec<(Arc<dyn ModelPort>, String)> = targets[index + 1..].to_vec();
        let cursor = FallbackCursor {
            stream,
            remaining,
            request,
            emitted: false,
        };
        let stream = stream::unfold(cursor, |mut cursor| async move {
            loop {
                match cursor.stream.next().await {
                    Some(Ok(delta)) => {
                        cursor.emitted = true;
                        return Some((Ok(delta), cursor));
                    }
                    Some(Err(err)) => {
                        if cursor.emitted || cursor.remaining.is_empty() {
                            return Some((Err(err), cursor));
                        }
                        // 还没出字，可以安静地换下一个；一旦换成功就继续读。
                        let mut switched = None;
                        while let Some((port, model)) = cursor.remaining.first().cloned() {
                            cursor.remaining.remove(0);
                            let mut attempt = cursor.request.clone();
                            attempt.model = model;
                            match port.stream_chat(attempt).await {
                                Ok(next) => {
                                    switched = Some(next);
                                    break;
                                }
                                Err(next_err) => {
                                    tracing::warn!(error = %next_err, "备用模型也失败");
                                }
                            }
                        }
                        match switched {
                            Some(next) => {
                                cursor.stream = next;
                                continue;
                            }
                            None => return Some((Err(err), cursor)),
                        }
                    }
                    None => return None,
                }
            }
        });
        Ok(ChatStream::new(stream))
    }

    fn supports_native_tools(&self) -> bool {
        if self.default_port().supports_native_tools() {
            return true;
        }
        self.routes
            .read()
            .map(|routes| routes.values().any(|port| port.supports_native_tools()))
            .unwrap_or(false)
    }

    async fn list_models(&self) -> Result<Vec<ModelCatalogEntry>, LlmError> {
        // 默认网关的错误不能悄悄吞成空目录：界面需要知道是“上游没拉动”，
        // 还是“上游明确返回了 0 个模型”。但如果其他已配置服务商还能给出模型，
        // 仍然把它们列出来，避免一个坏掉的默认口挡住所有可选模型。
        let (mut models, default_error) = match self.default_port().list_models().await {
            Ok(models) => (models, None),
            Err(err) => {
                tracing::warn!(error = %err, "默认网关模型目录读取失败");
                (Vec::new(), Some(err))
            }
        };
        let routes: Vec<(String, Arc<dyn ModelPort>)> = self
            .routes
            .read()
            .map(|routes| {
                routes
                    .iter()
                    .map(|(id, port)| (id.clone(), Arc::clone(port)))
                    .collect()
            })
            .unwrap_or_default();
        let catalogs = self
            .catalogs
            .read()
            .map(|catalogs| catalogs.clone())
            .unwrap_or_default();
        for (id, port) in routes {
            let entries = if let Some(catalog) = catalogs.get(&id) {
                catalog.clone()
            } else {
                match port.list_models().await {
                    Ok(entries) => entries,
                    Err(err) => {
                        tracing::warn!(provider = %id, error = %err, "服务商模型目录读取失败");
                        Vec::new()
                    }
                }
            };
            for mut entry in entries {
                entry.id = format!("{id}/{}", entry.id);
                models.push(entry);
            }
        }
        models.sort_by(|left, right| left.id.cmp(&right.id));
        models.dedup_by(|left, right| left.id == right.id);
        if models.is_empty() {
            if let Some(err) = default_error {
                return Err(err);
            }
        }
        Ok(models)
    }
}

// ---------------------------------------------------------------------------
