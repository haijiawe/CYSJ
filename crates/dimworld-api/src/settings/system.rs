//! 服务自身的信息与配置：server/usage/provider/extension、全局与单会话设置、备份。

use super::*;

pub(crate) fn validate_chat_settings(settings: &ChatSettings) -> Result<(), ApiError> {
    if let Some(t) = settings.temperature
        && !(0.0..=2.0).contains(&t)
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "temperature 必须在 0..=2",
        ));
    }
    if let Some(p) = settings.top_p
        && !(0.0..=1.0).contains(&p)
    {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "top_p 必须在 0..=1"));
    }
    if let Some(tokens) = settings.max_tokens
        && !(1..=200_000).contains(&tokens)
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "max_tokens 必须在 1..=200000",
        ));
    }
    if let Some(depth) = settings.author_note_depth
        && depth > 100
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "author_note_depth 不能超过 100",
        ));
    }
    if let Some(interval) = settings.author_note_interval
        && interval > 1000
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "author_note_interval 不能超过 1000",
        ));
    }
    if let Some(position) = settings.author_note_position
        && !(0..=2).contains(&position)
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "author_note_position 只能是 0/1/2",
        ));
    }
    if let Some(role) = settings.author_note_role
        && !(0..=2).contains(&role)
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "author_note_role 只能是 0/1/2",
        ));
    }
    for (name, value) in [
        ("scenario_override", settings.scenario_override.as_deref()),
        (
            "system_prompt_override",
            settings.system_prompt_override.as_deref(),
        ),
    ] {
        if let Some(value) = value
            && value.chars().count() > 4000
        {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("{name} 不能超过 4000 字符"),
            ));
        }
    }
    if let Some(name) = &settings.user_name
        && name.chars().count() > 64
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "user_name 不能超过 64 字符",
        ));
    }
    if let Some(memory) = &settings.memory_summary
        && memory.chars().count() > 4000
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "memory_summary 不能超过 4000 字符",
        ));
    }
    if let Some(order) = &settings.prompt_order {
        if order.is_empty() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "prompt_order 不能为空",
            ));
        }
        if order.len() > PromptSection::ALL.len() {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                format!("prompt_order 不能超过 {} 个区块", PromptSection::ALL.len()),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        if order.iter().any(|section| !seen.insert(*section)) {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "prompt_order 不能包含重复区块",
            ));
        }
    }
    if let Some(instruct) = &settings.instruct {
        for (name, value) in [
            ("system_prefix", &instruct.system_prefix),
            ("system_suffix", &instruct.system_suffix),
            ("user_prefix", &instruct.user_prefix),
            ("user_suffix", &instruct.user_suffix),
            ("assistant_prefix", &instruct.assistant_prefix),
            ("assistant_suffix", &instruct.assistant_suffix),
            ("story_string_prefix", &instruct.story_string_prefix),
            ("story_string_suffix", &instruct.story_string_suffix),
            ("stop_sequence", &instruct.stop_sequence),
        ] {
            if value.chars().count() > 1000 {
                return Err(ApiError::new(
                    StatusCode::BAD_REQUEST,
                    format!("instruct.{name} 不能超过 1000 字符"),
                ));
            }
        }
    }
    Ok(())
}

pub(crate) async fn server_info(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<ServerInfo>, ApiError> {
    // 校准文件是同步读；放进 blocking 池，别在请求线程里碰磁盘。
    let info = state
        .blocking(|state| {
            let calibration = crate::tokenizer::load(&state.engine);
            Ok(ServerInfo {
                model: state.engine.config.model.clone(),
                data_dir: state.engine.store.root().display().to_string(),
                api_base: state.engine.config.api_base.clone(),
                max_context: state.engine.config.max_context,
                summary_trigger_ratio: state.engine.config.summary_trigger_ratio,
                summary_keep_ratio: state.engine.config.summary_keep_ratio,
                summary_min_new_ratio: state.engine.config.summary_min_new_ratio,
                tokenizer: state.engine.config.tokenizer.label().to_string(),
                tokenizer_exact: state.engine.config.tokenizer.is_exact(),
                estimate_scale: calibration.scale(),
                tokenizer_samples: calibration.samples,
                embedding_provider: state.services.embedding_provider.clone(),
                embedding_model: state.services.embedding_model.clone(),
            })
        })
        .await?;
    Ok(Json(info))
}

pub(crate) async fn get_usage(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<UsageResponse>, ApiError> {
    let day = current_day_index();
    let summary: UsageSummary = state
        .engine
        .store
        .usage_summary(day)
        .map_err(ApiError::from_store)?;
    let limit = state.limits.daily_token_limit;
    let total = summary.total_tokens;
    Ok(Json(UsageResponse {
        utc_day_index: day,
        summary: serde_json::to_value(summary).unwrap_or_default(),
        daily_token_limit: limit,
        remaining_tokens: limit.map(|limit| limit.saturating_sub(total)),
    }))
}

fn extension_info(manifest: &ExtensionManifest) -> ExtensionInfo {
    ExtensionInfo {
        id: manifest.id.clone(),
        label: manifest.label.clone(),
        description: manifest.description.clone(),
        scope: match manifest.scope {
            dimworld_ext::ExtensionScope::Backend => ExtensionScope::Backend,
            dimworld_ext::ExtensionScope::Frontend => ExtensionScope::Frontend,
            dimworld_ext::ExtensionScope::Both => ExtensionScope::Both,
        },
        endpoints: manifest.endpoints.clone(),
        enabled: manifest.enabled,
        builtin: manifest.builtin,
    }
}

fn provider_summary(info: &dimworld_llm::ProviderInfo) -> ProviderSummary {
    ProviderSummary {
        id: info.id.to_string(),
        label: info.label.to_string(),
        protocol: info.protocol.to_string(),
        default_base_url: info.default_base_url.to_string(),
        default_model: info.default_model.to_string(),
    }
}

pub(crate) async fn list_providers(State(state): State<Arc<ApiState>>) -> Json<ProvidersResponse> {
    let current = provider_info(&state.provider_id);
    let protocol_label = match state.provider_id.as_str() {
        "openai-compatible" => "OpenAI 兼容协议",
        "text-completion" => "Text Completion 协议",
        "anthropic" => "Anthropic 协议",
        "gemini" => "Gemini 协议",
        _ => "自定义",
    };
    Json(ProvidersResponse {
        current: state.provider_id.clone(),
        current_label: current
            .map(|p| p.label.to_string())
            .unwrap_or_else(|| protocol_label.to_string()),
        catalog: provider_catalog().iter().map(provider_summary).collect(),
        note: "26 个上游来源已归并到 4 个协议族；同一协议下换 base_url/model 即可。".into(),
    })
}

pub(crate) async fn list_extensions(
    State(state): State<Arc<ApiState>>,
) -> Json<ExtensionsResponse> {
    let manifests = state.extensions.list();
    Json(ExtensionsResponse {
        extensions: manifests.iter().map(extension_info).collect(),
        summary: state.extensions.summary(),
    })
}

pub(crate) async fn reload_extensions(
    State(state): State<Arc<ApiState>>,
) -> Json<ExtensionsResponse> {
    let count = state.extensions.reload();
    tracing::info!(count, "扩展清单已重新扫描");
    let manifests = state.extensions.list();
    Json(ExtensionsResponse {
        extensions: manifests.iter().map(extension_info).collect(),
        summary: state.extensions.summary(),
    })
}

#[derive(Debug, Deserialize)]
pub(crate) struct ExtensionToggle {
    enabled: bool,
}

pub(crate) async fn toggle_extension(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<ExtensionToggle>,
) -> Result<Json<ExtensionManifest>, ApiError> {
    let manifest = state
        .extensions
        .set_enabled(&id, body.enabled)
        .map_err(ApiError::from_extension)?;
    Ok(Json(manifest))
}

pub(crate) fn require_extension(state: &ApiState, id: &str) -> Result<(), ApiError> {
    if state.extensions.is_enabled(id) {
        Ok(())
    } else {
        Err(ApiError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            format!("扩展 {id} 已被关闭"),
        ))
    }
}

#[derive(Serialize)]
pub(crate) struct ModelCatalogResponse {
    current: String,
    default_reasoning_effort: Option<String>,
    models: Vec<dimworld_llm::ModelCatalogEntry>,
}

/// 把网关的 `/v1/models` 翻成前端能直接用的型号、上下文、最大输出和
/// 思考档位。网关不可达时返回 502，前端保留手填输入，不影响聊天。
pub(crate) async fn list_models(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<ModelCatalogResponse>, ApiError> {
    let models = state
        .engine
        .model
        .list_models()
        .await
        .map_err(|err| ApiError::new(StatusCode::BAD_GATEWAY, err.to_string()))?;
    Ok(Json(ModelCatalogResponse {
        current: state.engine.config.model.clone(),
        default_reasoning_effort: state.engine.config.preset.reasoning_effort.clone(),
        models,
    }))
}

pub(crate) async fn get_settings(State(state): State<Arc<ApiState>>) -> Json<SettingsResponse> {
    let defaults = state.engine.default_chat_settings();
    let sections: Vec<PromptSectionInfo> = PromptSection::ALL
        .iter()
        .map(|section| PromptSectionInfo {
            id: section.id().to_string(),
            label: section.label().to_string(),
        })
        .collect();
    let config = &state.engine.config;
    Json(SettingsResponse {
        model: config.model.clone(),
        api_base: config.api_base.clone(),
        max_context: config.max_context,
        reserved_tokens: config.reserved_tokens,
        scan_depth: config.scan_depth,
        world_info_budget_ratio: config.world_info_budget_ratio,
        world_info_budget_cap: config.world_info_budget_cap,
        world_info_random_each_generation: config.world_info_random_each_generation,
        tokenizer: config.tokenizer.label().to_string(),
        tokenizer_exact: config.tokenizer.is_exact(),
        estimate_scale: config.estimate_scale,
        recursive_world_info: config.recursive_world_info,
        max_recursion_steps: config.max_recursion_steps,
        world_info_min_activations: config.world_info_min_activations,
        world_info_min_activations_depth_max: config.world_info_min_activations_depth_max,
        world_info_group_scoring: config.world_info_use_group_scoring,
        daily_token_limit: state.limits.daily_token_limit,
        rate_limit_per_minute: state.limits.rate_limit_per_minute,
        prompt_order: DEFAULT_PROMPT_ORDER.to_vec(),
        prompt_sections: sections,
        instruct: InstructSettings::default(),
        defaults,
        provider: state.provider_id.clone(),
        services: ServiceFlags {
            tts: state.services.tts.is_some(),
            asr: state.services.transcription.is_some(),
            streaming_asr: state.services.streaming_asr.is_some(),
            image: state.services.image.is_some(),
            image_local: state.services.image_local,
            image_cloud: state.services.image_cloud,
            image_free: state.services.image_free,
            image_default: state.services.image_default.clone(),
            embedding: state.services.embedding.is_some(),
            embedding_model: state.services.embedding_model.clone(),
            tts_voice: state.services.tts_voice.clone(),
            image_model: state.services.image_model.clone(),
        },
        extensions: state.extensions.summary(),
    })
}

pub(crate) async fn get_chat_settings(
    State(state): State<Arc<ApiState>>,
    Path((character, chat)): Path<(String, String)>,
) -> Result<Json<ChatSettings>, ApiError> {
    let chat = state
        .engine
        .store
        .load_chat(&character, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(chat.settings()))
}

pub(crate) async fn save_chat_settings(
    State(state): State<Arc<ApiState>>,
    Path((character, chat_id)): Path<(String, String)>,
    Json(settings): Json<ChatSettings>,
) -> Result<Json<ChatSettings>, ApiError> {
    let mut chat = state
        .engine
        .store
        .load_chat(&character, &chat_id)
        .map_err(ApiError::from_store)?;
    let mut settings = settings;
    if settings.variables.is_none() {
        settings.variables = chat.settings().variables;
    }
    validate_chat_settings(&settings)?;
    chat.set_settings(&settings);
    state
        .engine
        .store
        .save_chat(&character, &chat_id, &chat)
        .map_err(ApiError::from_store)?;
    Ok(Json(settings))
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct BackupCreateRequest {
    #[serde(default)]
    label: Option<String>,
}

/// store 的 `BackupInfo` 是磁盘侧形状；契约层只认自己那份。
pub(crate) fn backup_summary(info: &dimworld_store::BackupInfo) -> BackupSummary {
    BackupSummary {
        id: info.id.clone(),
        label: info.label.clone(),
        created_at_ms: info.created_at_ms,
        files: info.files,
        bytes: info.bytes,
    }
}

pub(crate) async fn list_backups(
    State(state): State<Arc<ApiState>>,
) -> Result<Json<BackupListResponse>, ApiError> {
    let backups = state
        .blocking(|state| {
            state
                .engine
                .store
                .list_backups()
                .map_err(ApiError::from_store)
        })
        .await?;
    Ok(Json(BackupListResponse {
        backups: backups.iter().map(backup_summary).collect(),
    }))
}

pub(crate) async fn create_backup(
    State(state): State<Arc<ApiState>>,
    Json(body): Json<BackupCreateRequest>,
) -> Result<Json<BackupResponse>, ApiError> {
    let label = body.label.unwrap_or_else(|| "manual".into());
    // 备份会先复制普通文件再 VACUUM 消息库；独占写锁确保复制期间没有新的
    // 写入把 header 与消息正文拆成两个时间点。middleware 对 POST /api/backups
    // 跳过读锁，避免这里自己等自己。
    let _maintenance = state.maintenance.write().await;
    let backup = state
        .blocking(move |state| {
            state
                .engine
                .store
                .create_backup(&label)
                .map_err(ApiError::from_store)
        })
        .await?;
    Ok(Json(BackupResponse {
        backup: backup_summary(&backup),
    }))
}

#[derive(Debug, Deserialize)]
pub(crate) struct RestoreBackupRequest {
    #[serde(default)]
    confirm: bool,
}

pub(crate) async fn restore_backup(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
    Json(body): Json<RestoreBackupRequest>,
) -> Result<Json<RestoreBackupResponse>, ApiError> {
    if !body.confirm {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "恢复会覆盖当前数据，必须传 confirm=true",
        ));
    }
    // 恢复期间禁止新的 API 请求进入（middleware 拿读锁），这里独占写锁。
    let _maintenance = state.maintenance.write().await;
    let restore_id = id.clone();
    let safety = state
        .blocking(move |state| {
            state
                .engine
                .store
                .restore_backup(&restore_id)
                .map_err(ApiError::from_store)
        })
        .await?;
    // 恢复会整库覆盖，必须留痕：谁、从哪份备份、覆盖前存了哪份。
    tracing::warn!(
        backup = id.as_str(),
        safety_backup = safety.id.as_str(),
        "已从备份恢复数据"
    );
    Ok(Json(RestoreBackupResponse {
        ok: true,
        safety_backup: backup_summary(&safety),
    }))
}

pub(crate) async fn delete_backup(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<String>,
) -> Result<Json<OkResponse>, ApiError> {
    let backup_id = id;
    state
        .blocking(move |state| {
            state
                .engine
                .store
                .delete_backup(&backup_id)
                .map_err(ApiError::from_store)
        })
        .await?;
    Ok(Json(OkResponse::default()))
}
