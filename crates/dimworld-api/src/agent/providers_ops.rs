//! 服务商配置的视图、校验、唯一 ID 与探测操作。

use super::*;

impl ProviderRegistry {
    pub(crate) fn list(&self) -> ProviderListResponse {
        let store = self
            .store
            .read()
            .map(|store| store.clone())
            .unwrap_or_default();
        let override_default = store
            .providers
            .iter()
            .find(|record| record.id == self.default_id);
        let default = match override_default {
            Some(record) => ProviderView {
                id: record.id.clone(),
                name: record.name.clone(),
                protocol: record.protocol.clone(),
                base_url: record.base_url.clone(),
                model_count: record.models.len(),
                has_key: !record.api_key.trim().is_empty(),
                builtin: true,
                models: record.models.clone(),
            },
            None => ProviderView {
                id: self.default_id.clone(),
                name: "内置网关".to_string(),
                protocol: "openai-compatible".to_string(),
                base_url: self.default_base.clone(),
                model_count: 0,
                has_key: true,
                builtin: true,
                models: Vec::new(),
            },
        };
        let providers = store
            .providers
            .iter()
            .filter(|record| record.id != self.default_id)
            .map(|record| self.view(record))
            .collect();
        ProviderListResponse {
            default,
            providers,
            protocols: [
                "openai-compatible",
                "text-completion",
                "anthropic",
                "gemini",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            fallbacks: self.fallbacks(),
        }
    }

    pub(super) fn get_record(&self, id: &str) -> Option<ProviderRecord> {
        self.store
            .read()
            .ok()?
            .providers
            .iter()
            .find(|record| record.id == id)
            .cloned()
    }

    pub(super) fn validate(
        input: &ProviderInput,
        editing: Option<&ProviderRecord>,
    ) -> Result<ProviderRecord, ApiError> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "服务商名称不能为空"));
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("服务商名称最多 {MAX_NAME_CHARS} 个字符"),
            ));
        }
        let kind = ProviderKind::from_id(input.protocol.trim()).ok_or_else(|| {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "协议只能是 openai-compatible / text-completion / anthropic / gemini",
            )
        })?;
        let base_url = input.base_url.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "Base URL 不能为空"));
        }
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "Base URL 必须以 http:// 或 https:// 开头",
            ));
        }
        let mut models = input.models.clone();
        if models.len() > MAX_MODELS {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("单个服务商最多 {MAX_MODELS} 个模型"),
            ));
        }
        for model in &mut models {
            *model = model.clone().clean()?;
        }
        let mut seen = std::collections::BTreeSet::new();
        models.retain(|model| seen.insert(model.id.clone()));

        let id = editing
            .map(|record| record.id.clone())
            .or_else(|| input.id.clone())
            .map(|value| slug(&value))
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| {
                let from_name = slug(name);
                if from_name.is_empty() {
                    "provider".to_string()
                } else {
                    from_name
                }
            });
        if id.is_empty() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "服务商 id 不能为空，请用字母或数字命名",
            ));
        }
        let api_key = if input.clear_api_key {
            String::new()
        } else if let Some(key) = input
            .api_key
            .as_ref()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
        {
            key.to_string()
        } else {
            editing
                .map(|record| record.api_key.clone())
                .unwrap_or_default()
        };
        Ok(ProviderRecord {
            id,
            name: name.to_string(),
            protocol: kind.id().to_string(),
            base_url,
            api_key,
            models,
        })
    }

    pub(super) fn unique_id(&self, base: &str, editing: Option<&str>) -> String {
        let mut candidate = base.to_string();
        let mut index = 2;
        loop {
            let clash = candidate == self.default_id
                || self
                    .store
                    .read()
                    .map(|store| {
                        store.providers.iter().any(|record| {
                            record.id == candidate && Some(record.id.as_str()) != editing
                        })
                    })
                    .unwrap_or(false);
            if !clash {
                return candidate;
            }
            candidate = format!("{base}-{index}");
            index += 1;
        }
    }

    pub(crate) async fn probe(&self, input: &ProbeInput) -> Result<Vec<ProviderModel>, ApiError> {
        let kind = ProviderKind::from_id(input.protocol.trim())
            .ok_or_else(|| ApiError::new(StatusCode::BAD_REQUEST, "未知的服务商协议"))?;
        let base_url = input.base_url.trim().trim_end_matches('/');
        if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
            return Err(ApiError::new(StatusCode::BAD_REQUEST, "Base URL 不合法"));
        }
        let key = input
            .api_key
            .as_ref()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .or_else(|| {
                input
                    .provider_id
                    .as_deref()
                    .and_then(|id| self.get_record(id))
                    .map(|record| record.api_key)
            })
            .unwrap_or_default();
        let port = create_provider(kind.id(), base_url, &key);
        Ok(port
            .list_models()
            .await
            .map_err(|err| ApiError::new(StatusCode::BAD_GATEWAY, err.to_string()))?
            .into_iter()
            .map(ProviderModel::from_catalog)
            .collect())
    }
}

fn slug(value: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in value.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    out.trim_matches('-').to_string()
}
