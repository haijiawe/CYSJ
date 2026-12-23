//! HTTP 路由装配：把所有页面、API、静态目录与中间件接到同一个 Router。
//!
//! 这里只负责路由表和中间件顺序，具体 handler 仍留在各业务模块，
//! 避免继续把 500+ 行路由声明堆在 lib.rs 里。

use crate::*;

pub fn router(state: Arc<ApiState>) -> Router {
    let web_dir = state.web_dir.clone();
    let media_dir = state.engine.store.media_dir();
    // `/media` 里的 TTS 音频和生成图也是用户数据，不能因为不是 `/api` 就裸奔。
    // 单独挂一层，避免把 OAuth 回调和静态页面一起拦掉。
    let media = Router::new()
        .nest_service("/media", ServeDir::new(media_dir))
        .layer(middleware::from_fn_with_state(state.clone(), require_token));
    let mut api = Router::new()
        .route("/", get(index_page))
        .route("/index.html", get(index_page))
        .route("/backstage", get(backstage_page))
        .route("/backstage.html", get(backstage_page))
        .route("/agent", get(agent_entry_redirect))
        .route("/agent.html", get(agent_entry_redirect))
        .route("/browser", get(browser_page))
        .route("/browser.html", get(browser_page))
        .route("/manage.html", get(legacy_manage_page))
        .route("/admin", get(legacy_admin_page))
        .route("/admin.html", get(legacy_admin_page))
        .route("/ui-layout.html", get(layout_page))
        .route("/api/health", get(health))
        .route("/api/metrics", get(metrics))
        .route("/api/client-metrics", post(client_metric))
        .route("/api/server", get(server_info))
        .route("/api/usage", get(get_usage))
        .route("/api/agent/run", post(agent::run))
        .route("/api/agent/run/stream", post(agent::run_stream))
        .route("/api/agent/roles", get(agent::list_roles))
        .route(
            "/api/agent/roles/{id}",
            axum::routing::put(agent::save_role),
        )
        .route("/api/agent/team", post(agent::run_agent_team))
        .route(
            "/api/agent/events",
            get(agent::list_events).post(agent::save_events),
        )
        .route(
            "/api/agent/watch/tasks",
            get(agent::watch::list_tasks).post(agent::watch::create_task),
        )
        .route("/api/agent/watch/tasks/{id}", get(agent::watch::get_task))
        .route(
            "/api/agent/watch/tasks/{id}/cancel",
            post(agent::watch::cancel_task),
        )
        .route("/api/agent/tools", get(agent::list_tools))
        .route("/api/agent/browser", get(browser_ui::state))
        .route("/api/agent/browser/action", post(browser_ui::action))
        .route("/api/agent/browser/screenshot", get(browser_ui::screenshot))
        .route("/api/agent/mcp", get(agent::mcp_status))
        .route("/api/agent/mcp/reload", post(agent::mcp_reload))
        .route("/api/agent/mcp/servers", post(mcp_admin::upsert_server))
        .route("/api/agent/mcp/test", post(mcp_admin::test_server))
        .route("/api/agent/mcp/import", post(mcp_admin::import_config))
        .route("/api/agent/mcp/export", get(mcp_admin::export_config))
        .route("/api/agent/mcp/config", put(mcp_admin::set_config_path))
        .route("/api/agent/mcp/backups", get(mcp_admin::list_backups))
        .route(
            "/api/agent/mcp/backups/{name}/restore",
            post(mcp_admin::restore_backup),
        )
        .route(
            "/api/agent/mcp/servers/{name}",
            get(mcp_admin::get_server)
                .put(mcp_admin::put_server)
                .patch(mcp_admin::patch_server)
                .delete(mcp_admin::delete_server),
        )
        .route(
            "/api/agent/mcp/servers/{name}/test",
            post(mcp_admin::test_named_server),
        )
        .route(
            "/api/agent/mcp/servers/{name}/oauth/start",
            post(mcp_admin::start_oauth),
        )
        .route(
            "/api/agent/mcp/servers/{name}/resources",
            get(mcp_admin::list_resources),
        )
        .route(
            "/api/agent/mcp/servers/{name}/resources/read",
            post(mcp_admin::read_resource),
        )
        .route(
            "/api/agent/mcp/servers/{name}/prompts",
            get(mcp_admin::list_prompts),
        )
        .route(
            "/api/agent/mcp/servers/{name}/prompts/get",
            post(mcp_admin::get_prompt),
        )
        .route(
            "/api/agent/mcp/servers/{name}/notifications",
            get(mcp_admin::server_notifications),
        )
        .route(
            "/api/agent/mcp/servers/{name}/refresh",
            post(mcp_admin::refresh_server_tools),
        )
        .route("/api/agent/runs", get(agent::list_runs))
        .route("/api/agent/runs/search", get(agent::search_runs))
        .route("/api/agent/runs/{id}/subagents", get(agent::subagent_tree))
        .route("/api/agent/sessions/{id}", get(agent::get_session))
        .route(
            "/api/agent/runs/{id}",
            get(agent::get_run).delete(agent::delete_run),
        )
        .route("/api/agent/runs/{id}/cancel", post(agent::cancel_run))
        .route("/api/agent/runs/{id}/steer", post(agent::steer_run))
        .route("/api/agent/runs/{id}/approvals", get(agent::list_approvals))
        .route(
            "/api/agent/runs/{id}/approvals/{approval_id}",
            post(agent::decide_approval),
        )
        .route("/api/agent/runs/{id}/resume", post(agent::resume_run))
        .route(
            "/api/agent/runs/{id}/resume/stream",
            post(agent::resume_run_stream),
        )
        .route("/api/agent/runs/{id}/fork", post(agent::fork_run))
        .route(
            "/api/agent/runs/{id}/context",
            get(agent::list_context).post(agent::compress_context),
        )
        .route(
            "/api/agent/runs/{id}/context/search",
            get(agent::search_context),
        )
        .route(
            "/api/agent/runs/{id}/context/{block_id}",
            get(agent::get_context_block),
        )
        .route("/api/agent/hooks", get(agent::get_agent_hooks))
        .route("/api/agent/runs/{id}/hooks", get(agent::list_hooks))
        .route(
            "/api/agent/runs/{id}/goal",
            get(agent::get_goal).post(agent::create_goal),
        )
        .route(
            "/api/agent/runs/{id}/goal/continue",
            post(agent::continue_goal),
        )
        .route("/api/agent/runs/{id}/goal/end", post(agent::end_goal))
        .route("/api/agent/runs/{id}/goal/drive", post(agent::drive_goal))
        .route("/api/agent/boards", get(agent::board::list_boards))
        .route("/api/agent/boards/{name}", get(agent::board::get_board))
        .route(
            "/api/agent/boards/{name}/tasks",
            post(agent::board::add_task),
        )
        .route(
            "/api/agent/boards/{name}/tasks/{task_id}",
            patch(agent::board::edit_task),
        )
        .route(
            "/api/agent/boards/{name}/tasks/{task_id}/claim",
            post(agent::board::claim_task),
        )
        .route(
            "/api/agent/boards/{name}/tasks/{task_id}/complete",
            post(agent::board::complete_task),
        )
        .route(
            "/api/agent/boards/{name}/tasks/{task_id}/reopen",
            post(agent::board::reopen_task),
        )
        .route(
            "/api/agent/boards/{name}/tasks/{task_id}/reassign",
            post(agent::board::reassign_task),
        )
        .route("/api/creator/draft", post(creator::draft))
        .route(
            "/api/creator/consistency/check",
            post(consistency::consistency_check),
        )
        .route("/api/creator/novel/adopt", post(novel::adopt))
        .route("/api/creator/novel/remix", post(novel::remix))
        .route(
            "/api/creator/novel/projects",
            get(novel::list_projects).post(novel::save_project),
        )
        .route("/api/creator/novel/search", get(novel::search_projects))
        .route("/api/creator/novel/books/index", post(novel::index_book))
        .route("/api/creator/novel/sources/{hash}", get(novel::get_source))
        .route("/api/creator/research/search", post(research::search))
        .route("/api/creator/research/fetch", post(research::fetch))
        .route("/api/creator/research/note", post(research::save_note))
        .route("/api/agent/workspace/files", get(research::list_workspace))
        .route(
            "/api/agent/workspace/file",
            get(research::read_workspace_file),
        )
        .route(
            "/api/creator/novel/projects/{id}",
            get(novel::get_project).delete(novel::delete_project),
        )
        .route(
            "/api/creator/novel/projects/{id}/restore",
            post(novel::restore_project),
        )
        .route(
            "/api/creator/novel/projects/{id}/undo",
            post(novel::undo_adopt),
        )
        .route("/api/providers", get(list_providers))
        .route("/api/extensions", get(list_extensions))
        .route("/api/extensions/reload", post(reload_extensions))
        .route(
            "/api/extensions/{id}",
            axum::routing::post(toggle_extension),
        )
        .route(
            "/api/characters",
            get(list_characters).post(create_character),
        )
        .route("/api/characters/import", post(import_character))
        .route("/api/characters/import-json", post(import_character_json))
        .route(
            "/api/characters/{id}",
            get(get_character)
                .put(update_character)
                .delete(delete_character),
        )
        .route(
            "/api/characters/{id}/avatar",
            get(get_avatar).put(put_avatar).delete(delete_avatar),
        )
        .route(
            "/api/characters/{id}/assets",
            get(list_character_assets).post(upload_character_asset),
        )
        .route(
            "/api/characters/{id}/assets/{asset_id}",
            get(get_character_asset).delete(delete_character_asset),
        )
        .route("/api/characters/{id}/export", get(export_character))
        .route("/api/characters/{id}/chats", get(list_chats))
        .route("/api/characters/{id}/chat-lineage", get(chat_lineage))
        .route("/api/characters/{id}/world-info", get(list_world_info))
        .route("/api/backups", get(list_backups).post(create_backup))
        .route("/api/backups/{id}/restore", post(restore_backup))
        .route("/api/backups/{id}", axum::routing::delete(delete_backup))
        .route("/api/actors", get(list_actors))
        .route("/api/actors/{id}", get(get_actor).put(save_actor))
        .route("/api/chats/search", get(search_chats))
        .route("/api/chats/recent", get(recent_chats))
        .route("/api/hooks", get(hooks::list_hooks).put(hooks::save_hooks))
        .route("/api/hooks/reload", post(hooks::reload_hooks))
        .route(
            "/api/chats/{character}/{chat}/settings",
            get(get_chat_settings).put(save_chat_settings),
        )
        .route(
            "/api/chats/{character}/{chat}/context",
            post(context_preview),
        )
        .route(
            "/api/chats/{character}/{chat}/memory/summarize",
            post(summarize_memory),
        )
        .route(
            "/api/chats/{character}/{chat}/memory/extract",
            post(extract_chat_memory),
        )
        .route(
            "/api/memory",
            get(list_memory).post(create_memory).delete(delete_memory),
        )
        .route("/api/memory/recall", post(recall_memory_api))
        .route("/api/memory/overview", get(memory_overview))
        .route("/api/memory/graph", get(memory_graph))
        .route("/api/memory/archive", post(archive_memory))
        .route("/api/memory/purge", post(purge_memory))
        .route("/api/memory/vectors/reindex", post(reindex_all_vectors))
        .route("/api/memory/{id}", axum::routing::put(update_memory))
        .route("/api/chats/{character}/{chat}/branch", post(branch_chat))
        .route(
            "/api/chats/{character}/{chat}/rollback",
            post(rollback_chat),
        )
        .route(
            "/api/chats/{character}/{chat}/snapshots",
            get(list_chat_snapshots),
        )
        .route(
            "/api/chats/{character}/{chat}/snapshots/{snapshot}/restore",
            post(restore_chat_snapshot),
        )
        .route(
            "/api/chats/{character}/{chat}/vectors/index",
            post(index_vectors),
        )
        .route(
            "/api/chats/{character}/{chat}/vectors/search",
            post(search_vectors),
        )
        .route(
            "/api/chats/{character}/{chat}/vectors/status",
            get(vector_status),
        )
        .route("/api/chats/{character}/{chat}/timeline", get(chat_timeline))
        .route(
            "/api/chats/{character}/{chat}/messages/{index}",
            axum::routing::patch(update_message).delete(delete_message),
        )
        .route(
            "/api/chats/{character}/{chat}/messages",
            axum::routing::put(batch_update_messages),
        )
        .route(
            "/api/chats/{character}/{chat}/messages/system",
            post(append_system_message),
        )
        .route(
            "/api/chats/{character}/{chat}/messages/{index}/swipe",
            post(set_swipe),
        )
        .route(
            "/api/chats/{character}/{chat}/messages/{index}/story-day",
            axum::routing::put(set_message_story_day),
        )
        .route(
            "/api/chats/{character}/{chat}/messages/{index}/swipes",
            post(add_swipe),
        )
        .route(
            "/api/chats/{character}/{chat}/messages/{index}/swipes/{swipe}",
            delete(delete_swipe),
        )
        .route(
            "/api/chats/{character}/{chat}/bookmarks",
            get(list_bookmarks).post(add_bookmark),
        )
        .route(
            "/api/chats/{character}/{chat}/bookmarks/{bookmark}",
            delete(remove_bookmark),
        )
        .route(
            "/api/chats/{character}/{chat}/state",
            get(scene::get_character_state).put(scene::put_character_state),
        )
        .route(
            "/api/chats/{character}/{chat}/state/extract",
            post(scene::extract_character_state),
        )
        .route(
            "/api/chats/{character}/{chat}/state/image",
            post(scene::generate_character_scene_image),
        )
        .route(
            "/api/chats/{character}/{chat}",
            get(get_chat).post(save_chat).delete(delete_chat),
        )
        .route("/api/chats/{character}/{chat}/export", get(export_chat))
        .route("/api/chats/{character}/{chat}/import", post(import_chat))
        .route("/api/chats/{character}/{chat}/rename", post(rename_chat))
        .route("/api/groups", get(list_groups).post(create_group))
        .route("/api/groups/duplicates", get(list_duplicate_members))
        .route(
            "/api/groups/{id}/merge-duplicates",
            post(merge_duplicate_members),
        )
        .route("/api/groups/import", post(import_group))
        .route(
            "/api/groups/{id}",
            get(get_group).put(update_group).delete(delete_group),
        )
        .route("/api/groups/{id}/export", get(export_group))
        .route("/api/groups/{id}/greetings", get(list_group_greetings))
        .route("/api/groups/{id}/next-scene", post(novel::next_novel_scene))
        .route("/api/groups/{id}/novel/distill", post(novel::distill_scene))
        .route(
            "/api/groups/{id}/novel/distill/apply",
            post(novel::apply_scene_facts),
        )
        .route(
            "/api/groups/{id}/chats",
            get(list_group_chats).post(create_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}",
            get(get_group_chat)
                .put(save_group_chat)
                .delete(delete_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/state",
            get(scene::get_group_state).put(scene::put_group_state),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/state/extract",
            post(scene::extract_group_state),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/state/image",
            post(scene::generate_group_scene_image),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/export",
            get(export_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/import",
            post(import_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/rename",
            post(rename_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/generate",
            post(generate_group),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/scene",
            post(ensemble::generate_group_scene),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/narrate",
            post(narrator::generate_scene_narrator),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/context",
            post(group_context_preview),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/settings",
            get(get_group_chat_settings).put(save_group_chat_settings),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/messages/system",
            post(append_group_system_message),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/messages/{index}",
            patch(update_group_message).delete(delete_group_message),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/rollback",
            post(rollback_group_chat),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/vectors/index",
            post(index_group_vectors),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/vectors/status",
            get(group_vector_status),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/vectors/search",
            post(search_group_vectors),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/memory/summarize",
            post(summarize_group_memory),
        )
        .route(
            "/api/groups/{id}/chats/{chat}/memory/extract",
            post(extract_group_memory),
        )
        .route(
            "/api/quick-replies",
            get(list_quick_replies).put(save_quick_replies),
        )
        .route(
            "/api/regex-rules",
            get(list_regex_rules).put(save_regex_rules),
        )
        .route("/api/personas", get(list_personas).put(save_personas))
        .route("/api/worlds", get(list_worlds))
        .route(
            "/api/worlds/{name}",
            get(get_world)
                .post(create_world)
                .put(save_world)
                .delete(delete_world),
        )
        .route("/api/worlds/{name}/export", get(export_world))
        .route("/api/tts", post(tts))
        .route("/api/asr", post(asr))
        .route("/api/asr/stream", get(asr_stream))
        .route("/api/translate", post(translate))
        .route("/api/images/generate", post(generate_image))
        .route("/api/generate", post(generate))
        .route("/api/models", get(list_models))
        .route(
            "/api/agent/attachments",
            post(agent::attachments::upload_attachment),
        )
        .route(
            "/api/agent/attachments/{id}",
            delete(agent::attachments::delete_attachment),
        )
        .route(
            "/api/agent/attachments/{id}/raw",
            get(agent::attachments::read_attachment),
        )
        .route(
            "/api/agent/providers",
            get(agent::providers::list_providers).post(agent::providers::create_provider_route),
        )
        .route(
            "/api/agent/providers/probe",
            post(agent::providers::probe_provider_route),
        )
        .route(
            "/api/agent/providers/fallbacks",
            get(agent::providers::get_fallbacks).put(agent::providers::set_fallbacks_route),
        )
        .route(
            "/api/agent/providers/{id}",
            put(agent::providers::update_provider_route)
                .delete(agent::providers::delete_provider_route),
        )
        .route("/api/settings", get(get_settings))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), require_token))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            maintenance_gate,
        ));
    if let Some(limiter) = RateLimiter::new(state.limits.rate_limit_per_minute.unwrap_or(0)) {
        api = api.layer(middleware::from_fn(move |request, next| {
            let limiter = Arc::clone(&limiter);
            async move { rate_limit(limiter, request, next).await }
        }));
    }
    // OAuth 回调由浏览器直接打开，拿不到自定义鉴权头；靠一次性 state 防伪。
    api.route("/oauth/mcp/callback", get(mcp_admin::oauth_callback))
        .layer(build_cors(&state.cors_origins))
        .layer(TraceLayer::new_for_http())
        .merge(media)
        .with_state(state)
        .fallback_service(ServeDir::new(web_dir))
        .layer(middleware::from_fn(reject_source_files))
        .layer(middleware::from_fn(security_headers))
        .layer(middleware::from_fn(cache_headers))
        .layer(CompressionLayer::new())
}
