        <button class="manage-btn ghost" data-chat-action="import">导入聊天</button>
        <button class="manage-btn ghost danger-text" data-chat-action="delete">删除会话</button>
      </div>
      <div class="group-chat-settings">
        <label>生成预设 <select data-group-preset><option value="">服务默认预设</option>${(state.presets || []).map((preset) => `<option value="${escapeHtml(preset.name)}" ${state.groupChatSettings?.preset_name === preset.name ? "selected" : ""}>${escapeHtml(preset.name)}</option>`).join("")}</select></label>
        <label>自动摘要阈值 <input type="number" min="0" step="1" data-group-auto-summary value="${Number(state.groupChatSettings?.auto_summarize_after) || 0}" placeholder="0=关闭"></label>
        <label class="member-auto"><input type="checkbox" data-group-auto-vector ${state.groupChatSettings?.auto_vector_index === false ? "" : "checked"}> 自动向量索引</label>
        <button class="manage-btn ghost" data-action="save-group-chat-settings">保存会话设置</button>
        <button class="manage-btn ghost" data-action="index-group-vectors">重建群向量</button>
        <span class="field-text dim">向量 ${state.groupVectorStatus ? `${state.groupVectorStatus.entries} 条 · ${escapeHtml(state.groupVectorStatus.model || "未配置")}` : "未建立"}；摘要写入群共享记忆；命名空间 group-${escapeHtml(state.selectedGroup || "")}。</span>
      </div>` : ""}
      ${chat ? transcript(chat, group, state) : ""}
    </div>`;
}

function transcript(chat, group, state) {
  const characters = state.characters || [];
  const names = Object.fromEntries(characters.map((c) => [c.id, c.name]));
  const strategy = group.speaker_strategy || "manual";
  const autoLabel = { round_robin: "轮转", mention: "点名/轮转", random: "随机", smart: "语义/权重" }[strategy] || "";
  const auto = strategy === "manual"
    ? ""
    : `<option value="">自动 · ${autoLabel}</option>`;
  const members = auto + group.members.map((id) => `<option value="${escapeHtml(id)}">${escapeHtml(names[id] || id)}</option>`).join("");
  const privateOptions = `<option value="">公开发言</option>` + group.members.map((id) => `<option value="${escapeHtml(id)}">悄悄话给 ${escapeHtml(names[id] || id)}</option>`).join("");
  return `
    <div class="group-transcript">
      ${chat.messages.map((msg) => {
        const isPrivate = msg.extra?.visibility === "private";
        const kind = msg.is_system ? "system" : msg.is_user ? "user" : "npc";
        const label = msg.is_system ? "旁白" : msg.is_user ? "User" : "角色";
        const usage = msg.extra?.dimworld_usage;
        const promptTokens = Number(usage?.prompt_tokens) || 0;
        const completionTokens = Number(usage?.completion_tokens) || 0;
        const totalTokens = promptTokens + completionTokens;
        const cachedTokens = Number(usage?.cached_tokens) || 0;
        const cacheBadge = cachedTokens > 0 ? ` · 缓 ${cachedTokens.toLocaleString("zh-CN")}` : "";
        const tokenBadge = usage
          ? `<span class="group-token" title="输入 ${promptTokens.toLocaleString("zh-CN")} / 输出 ${completionTokens.toLocaleString("zh-CN")} / 合计 ${totalTokens.toLocaleString("zh-CN")} tokens / 缓存命中 ${cachedTokens.toLocaleString("zh-CN")}">↑${promptTokens.toLocaleString("zh-CN")} ↓${completionTokens.toLocaleString("zh-CN")} = ${totalTokens.toLocaleString("zh-CN")}${cacheBadge}</span>`
          : "";
        return `<div class="group-msg ${kind} ${isPrivate ? "private" : ""}">
        <b>${escapeHtml(msg.name || label)}${msg.is_system ? ' <span class="group-private-tag">旁白</span>' : ""}${isPrivate ? ' <span class="group-private-tag">悄悄话</span>' : ""}</b>
        <div class="group-msg-body">
          ${msg.extra?.dimworld_reasoning ? `<details class="reasoning-box"><summary>思考过程</summary><div class="reasoning-content">${escapeHtml(msg.extra.dimworld_reasoning).replace(/\n/g, "<br>")}</div></details>` : ""}
          <span>${escapeHtml(msg.mes)}</span>${tokenBadge}
        </div>
      </div>`;
      }).join("") || '<div class="field-text dim">空会话，先选发言者开个头。</div>'}
      <div class="group-msg npc streaming" data-group-stream hidden></div>
    </div>
    <div class="group-compose">
      <select data-group-speaker>${members}</select>
      <select data-group-private>${privateOptions}</select>
      <input data-group-input placeholder="以用户身份说一句，让在场角色自己接…">
      <button class="manage-btn primary" data-action="send-group-scene">自由接话</button>
      <button class="manage-btn ghost" data-action="send-group">指定角色生成</button>
      <button class="manage-btn ghost" data-action="insert-narration">插入旁白</button>
      <button class="manage-btn ghost" data-action="preview-context">预览上下文</button>
    </div>
    <div class="group-context-preview" data-group-context hidden></div>
    <div class="group-auto-row">
      <button class="manage-btn ghost" data-action="auto-continue">自动连发</button>
      <span class="field-text dim">不追加用户消息，让下一位按群策略接着演；用于 NPC/bot 自动推进。手动策略请先在左侧选人。</span>
    </div>`;
}


