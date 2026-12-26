import { EVENTS } from "../events.ts";
// 工作台 · 事件绑定与启动
import { errorMessage, escapeAttr, escapeHtml, getJSON, setStatus, toast } from "./api.ts";
import { state } from "./state.ts";
import { installTelemetry } from "./telemetry.ts";
import { $, $$ } from "./dom.ts";
import { chatLabel, effective, messageText, userDisplayName } from "./format.ts";
import {
  addCustomPrompt,
  addPromptSection,
  collectCustomPromptsFromDom,
  moveCustomPrompt,
  movePromptSection,
  removeCustomPrompt,
  removePromptSection,
  resetPromptOrder,
} from "./generation-config.ts";
import { persistSettings, saveActorSettings } from "./settings.ts";
import { loadCharacters, renderCharacters, selectCharacter, CHARACTER_PAGE_SIZE } from "./characters.ts";
import { expandPage } from "./list-paging.ts";
import { openLineagePanel } from "./lineage.ts";
import { openSnapshotsPanel } from "./snapshots.ts";
import {
  initScenes,
  insertSceneNarration,
  loadGroupChat,
  loadSceneCatalog,
  newSceneChat,
  renderSceneNav,
  runFreeScene,
  selectSceneSpeaker,
  sendSceneMessage,
  sendSceneChain,
} from "./scenes.ts";
import {
  deleteCurrentChat,
  loadChat,
  loadRecentChats,
  newChat,
  openSearchHit,
  renameCurrentChat,
} from "./chats.ts";
import { showEmptyChat, renderMessages } from "./messages.ts";
import { handleMessageAction } from "./actions.ts";
import { initMainComposer } from "./composer-input.ts";
import { closeModal, openModal } from "./modal.ts";
import { renderCharacterInspector, renderWorld, refreshActorModelMeta, toggleWorld, openWorldbookForCurrentSession } from "./inspector.ts";
import { openCharacterCardEditor } from "./card-editor.ts";
import { loadModelCatalog } from "./models.ts";
import { renderAll } from "./render.ts";
import {
  extractChatMemory,
  generateMemorySummary,
  updateMemoryMeta,
} from "./memory.ts";
import { refreshContext, renderContext } from "./context.ts";
import { impersonate, insertNarration, send, stopGeneration } from "./generate.ts";
import { loadPersonas, loadQuickReplies, openDataModal, openPersonaManager } from "./data.ts";
import { runQuickReply } from "./quick.ts";
import { initShell } from "./shell.ts";
import { initAdmin } from "./admin.ts";
import { initCreator } from "./creator.ts";
import { initIntermission } from "./intermission.ts";
import { initVoice, syncVoiceAvailability } from "./voice.ts";
import { initComposerControls } from "./composer-controls.ts";
import { initMindPanel } from "./mind.ts";
import { initHooks } from "./hooks.ts";
import { initNovelMode } from "./novel.ts";
import { initExpressionStyleControls } from "./expressions.ts";
import {
  generateSceneImage,
  indexVectors,
  lastAssistantMessage,
  renderServiceBadges,
  speakLast,
  translateLast,
  vectorSearch,
  vectorStatus,
} from "./services.ts";

export function bind() {
  // 本场设置底部只保留一个全局内容管理入口（左轨「后台」仍是主入口）。
  $("#rightAdminBtn")?.addEventListener("click", () => {
    location.hash = "#admin/extensions";
  });
  const syncSettingsEmptyState = () => {
    const panel = $("#backstagePanel");
    if (!panel) return;
    const active = panel.querySelector<HTMLElement>(".right-tabs .tab.active")?.dataset.tab || "";
    const characterEmpty = active === "character" && !!panel.querySelector("#characterInspector > .empty-state");
    const mindEmpty = active === "mind" && !!panel.querySelector("#mindPanel > .empty-state");
    panel.classList.toggle("is-empty-tab", characterEmpty || mindEmpty);
    const budget = panel.querySelector<HTMLElement>("#characterBudgetField");
    if (budget) budget.hidden = characterEmpty;
  };
  $("#backstagePanel")?.addEventListener("click", (event: MouseEvent) => {
    if ((event.target as HTMLElement | null)?.closest(".right-tabs .tab")) {
      queueMicrotask(syncSettingsEmptyState);
    }
  });
  const charRoot = $("#characterInspector");
  if (charRoot) new MutationObserver(syncSettingsEmptyState).observe(charRoot, { childList: true, subtree: true });
  const mindRoot = $("#mindPanel");
  if (mindRoot) new MutationObserver(syncSettingsEmptyState).observe(mindRoot, { childList: true, subtree: true });
  syncSettingsEmptyState();
  document.addEventListener(EVENTS.composerModeChanged, () => renderMessages());
  document.addEventListener(EVENTS.expressionStyleChanged, () => {
    if (state.server) renderMessages({ keepScroll: true });
  });
  $("#charSearch").addEventListener("input", () => {
    renderCharacters();
  });
  $("#chatSearchResults")?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest("[data-search-index]");
    if (!button) return;
    const hit = state.chatSearchHits[Number(button.dataset.searchIndex)];
    openSearchHit(hit).catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#recentChatList")?.addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest("[data-recent-index]");
    if (!button) return;
    const hit = state.recentChats[Number(button.dataset.recentIndex)];
    openSearchHit(hit).catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#characterInspector").addEventListener("change", (event: Event) => {
    const target = event.target as HTMLInputElement;
    if (target.id === "actorModel") {
      refreshActorModelMeta();
      return;
    }
    if (target.id !== "greetingSelect") return;
    state.greetingIndex = Number(target.value) || 0;
    renderCharacterInspector();
  });
  $("#characterInspector").addEventListener("input", (event: Event) => {
    if ((event.target as HTMLInputElement).id !== "actorModel") return;
    refreshActorModelMeta();
  });
  $("#characterInspector").addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest('[data-action="new-chat-greeting"]');
    if (button) newChat(state.greetingIndex).catch((err: unknown) => toast(errorMessage(err), true));
    const actorButton = (event.target as HTMLElement).closest('[data-action="save-actor"]');
    if (actorButton) saveActorSettings().catch((err: unknown) => toast(errorMessage(err), true));
    const cardButton = (event.target as HTMLElement).closest('[data-action="edit-character-card"]');
    if (cardButton) openCharacterCardEditor().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#charList").addEventListener("click", (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    if (target.closest("[data-more-list='characters']")) {
      expandPage("characters", CHARACTER_PAGE_SIZE);
      renderCharacters();
      return;
    }
    const card = target.closest(".char");
    if (!card) return;
    if (state.sceneMode === "group") {
      selectSceneSpeaker(card.dataset.characterId || "");
      return;
    }
    selectCharacter(card.dataset.characterId || "").catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#messages").addEventListener("click", (event: MouseEvent) => {
    handleMessageAction(event).catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#sendBtn").addEventListener("click", () => {
    if (state.sceneMode === "group" && (state.scene?.castIds?.length || 0) > 1) {
      runFreeScene().catch((err: unknown) => toast(errorMessage(err), true));
      return;
    }
    if (state.sceneMode === "group") {
      sendSceneMessage("normal").catch((err: unknown) => toast(errorMessage(err), true));
      return;
    }
    send("normal");
  });
  $("#narrateBtn").addEventListener("click", () => {
    if (state.sceneMode === "group") {
      insertSceneNarration().catch((err: unknown) => toast(errorMessage(err), true));
      return;
    }
    insertNarration();
  });
  $("#impersonateBtn").addEventListener("click", () => {
    impersonate().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#continueBtn").addEventListener("click", () => {
    if (state.sceneMode === "group" && (state.scene?.castIds?.length || 0) > 1) {
      runFreeScene().catch((err: unknown) => toast(errorMessage(err), true));
      return;
    }
    if (state.sceneMode === "group") {
      sendSceneMessage("continue").catch((err: unknown) => toast(errorMessage(err), true));
      return;
    }
    send("continue");
  });
  $("#stopBtn").addEventListener("click", stopGeneration);
  $("#chainBtn").addEventListener("click", () => {
    sendSceneChain(3).catch((err: unknown) => toast(errorMessage(err), true));
  });
  const submitComposer = () => {
    if (state.sceneMode === "group" && (state.scene?.castIds?.length || 0) > 1) {
      runFreeScene().catch((err: unknown) => toast(errorMessage(err), true));
    } else if (state.sceneMode === "group") {
      sendSceneMessage("normal").catch((err: unknown) => toast(errorMessage(err), true));
    } else {
      send("normal");
    }
  };
  initMainComposer({
    onSubmit: submitComposer,
    onSteer: submitComposer,
    onChange: () => refreshContext(),
  });
  $("#saveSettingsBtn").addEventListener("click", () => persistSettings(true));
  $("#promptOrderList").addEventListener("click", (event: MouseEvent) => {
    const button = (event.target as HTMLElement).closest("[data-order-action]");
    const row = button?.closest("[data-section]");
    if (!button || !row) return;
    event.preventDefault();
    const id = row.dataset.section || "";
    const action = button.dataset.orderAction || "";
    if (action === "up") movePromptSection(id, -1);
    if (action === "down") movePromptSection(id, 1);
    if (action === "remove") removePromptSection(id);
  });
  $("#promptAddBtn").addEventListener("click", addPromptSection);
  $("#promptResetBtn").addEventListener("click", resetPromptOrder);
  $("#customPromptAddBtn").addEventListener("click", addCustomPrompt);
  $("#customPromptList").addEventListener("click", (event: MouseEvent) => {
    const row = (event.target as HTMLElement).closest(".custom-prompt-item");
    if (!row) return;
    const id = row.dataset.customId || "";
    const remove = (event.target as HTMLElement).closest("[data-custom-remove]");
    const move = (event.target as HTMLElement).closest("[data-custom-move]");
    if (remove) removeCustomPrompt(id);
    if (move) moveCustomPrompt(id, Number(move.dataset.customMove) || 0);
  });
  $("#customPromptList").addEventListener("input", () => {
    state.customPromptDraft = collectCustomPromptsFromDom();
  });
  $("#setMemorySummary").addEventListener("input", updateMemoryMeta);
  $("#clearMemoryBtn").addEventListener("click", () => {
    const area = $("#setMemorySummary");
    if (area) area.value = "";
    updateMemoryMeta();
  });
  $("#summarizeMemoryBtn").addEventListener("click", () => {
    generateMemorySummary().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#extractMemoryBtn").addEventListener("click", () => {
    extractChatMemory().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#refreshBtn").addEventListener("click", () => {
    if (state.sceneMode === "group" && state.scene?.group && state.groupChatId) {
      loadGroupChat(state.scene.group.id, state.groupChatId).catch((err: unknown) => toast(errorMessage(err), true));
      return;
    }
    if (state.character) loadChat(state.character!.id, state.chatId).catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#chatSelect").addEventListener("change", (event: Event) => {
    if (state.sceneMode === "group" && state.scene?.group) {
      loadGroupChat(state.scene.group.id, (event.target as HTMLInputElement).value).catch((err: unknown) => toast(errorMessage(err), true));
      return;
    }
    loadChat(state.character!.id, (event.target as HTMLInputElement).value).catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#newChatBtn").addEventListener("click", () => {
    newSceneChat().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#lineageBtn").addEventListener("click", () => {
    openLineagePanel().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#snapshotsBtn").addEventListener("click", () => {
    openSnapshotsPanel().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#quickStrip").addEventListener("click", (event: MouseEvent) => {
    const chip = (event.target as HTMLElement).closest("[data-quick-index]");
    if (!chip) return;
    const item = state.quickReplies[Number(chip.dataset.quickIndex)];
    if (!item) return;
    runQuickReply(item).catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#refreshContext").addEventListener("click", () => refreshContext(true));
  $("#ttsLastBtn").addEventListener("click", () => speakLast().catch((err: unknown) => toast(errorMessage(err), true)));
  $("#translateLastBtn").addEventListener("click", () => translateLast().catch((err: unknown) => toast(errorMessage(err), true)));
  $("#imageFromLastBtn").addEventListener("click", () => {
    const msg = lastAssistantMessage();
    if (msg) $("#imagePrompt").value = messageText(msg).slice(0, 1200);
  });
  $("#imageGenerateBtn").addEventListener("click", () => generateSceneImage().catch((err: unknown) => toast(errorMessage(err), true)));
  $("#vectorIndexBtn").addEventListener("click", () => indexVectors().catch((err: unknown) => toast(errorMessage(err), true)));
  $("#vectorStatusBtn").addEventListener("click", () => vectorStatus().catch((err: unknown) => toast(errorMessage(err), true)));
  $("#vectorSearchBtn").addEventListener("click", () => vectorSearch().catch((err: unknown) => toast(errorMessage(err), true)));

  $$("[data-tab-jump]").forEach((button) => {
    button.addEventListener("click", () => setTab(button.dataset.tabJump || ""));
  });
  $$(".tab").forEach((tab) => tab.addEventListener("click", () => setTab((tab as HTMLElement).dataset.tab || "")));

  $("#rightCloseBtn")?.addEventListener("click", () => $(".right")?.classList.remove("open"));
  $("#personaEditBtn").addEventListener("click", () => {
    // 手机上单独打开采样面板很容易找不到“备用显示名”；这里直接改当前会话的“你”。
    const displayName = userDisplayName();
    const currentName = displayName === "你" ? "" : displayName;
    const currentDesc = effective("persona_description") || "";
    openModal({
      title: "你的身份",
      body: `
        <label class="field-input-label">你的显示名<input class="field-input" id="personaNameInput" type="text" maxlength="64" placeholder="例如：旅人" value="${escapeAttr(currentName)}"></label>
        <label class="field-input-label" style="display:block;margin-top:10px">你的描述（可选）<textarea class="field-input" id="personaDescInput" rows="4" placeholder="身份、立场、说话方式……">${escapeHtml(currentDesc)}</textarea></label>
        <div class="modal-note">只改当前对话里的“你”，不会改角色卡。未绑定 Persona 时，对话和输入框都用这个名字。</div>`,
      confirmText: "保存",
      onOpen: () => {
        setTimeout(() => {
          const input = $("#personaNameInput");
          input?.focus();
          input?.select();
        }, 120);
      },
      onConfirm: async () => {
        const name = $("#personaNameInput").value.trim();
        const desc = $("#personaDescInput").value.trim();
        if (!name) throw new Error("名字不能为空");
        if (!state.chatReady || !state.chatId) throw new Error("先选中一个对话，再改名字");
        if (state.chatSettings?.persona_id) {
          throw new Error("当前绑定了 Persona，名字由 Persona 管理；先在生成配置里取消绑定或改 Persona 名称");
        }
        const nameField = $("#setUserName");
        const descField = $("#setPersona");
        if (!nameField || !descField) throw new Error("设置面板还没有准备好");
        nameField.value = name;
        descField.value = desc;
        const ok = await persistSettings(false);
        if (!ok) throw new Error("保存失败，请重试");
        toast("名字已更新");
      },
    });
  });
  $("#chatMoreBtn").addEventListener("click", () => {
    if (state.sceneMode === "group") {
      const group = state.scene?.group;
      openModal({
        title: "当前场景对话",
        body: `<div><b>场景</b>：${escapeHtml(state.scene?.title || "—")}</div>
          <div><b>群组</b>：${escapeHtml(group?.name || "—")}</div>
          <div><b>对话</b>：${escapeHtml(chatLabel(state.groupChatId) || "—")}</div>
          <div><b>在场</b>：${state.scene?.castIds?.length || 0} 位</div>
          <div class="modal-note">多人场景的群组、成员和对话管理仍在「后台 → 群聊」；这里只切换和演出。</div>`,
        confirmText: "关闭",
        onConfirm: async () => closeModal(),
      });
      return;
    }
    openModal({
      title: "当前会话",
      body: `<div><b>角色</b>：${escapeHtml(state.character?.name || "—")}</div>
          <div><b>会话 ID</b>：${escapeHtml(state.chatId || "—")}</div>
          <div><b>消息数</b>：${state.chatTotal || state.chat?.messages?.length || 0}</div>
          <div class="chat-action-row">
            <button type="button" class="ghost-btn" id="renameChatAction">重命名会话</button>
            <button type="button" class="ghost-btn danger" id="deleteChatAction">删除会话</button>
          </div>
          <div class="modal-note">会话文件在 data/chats/${escapeHtml(state.character?.id || "角色")}/${escapeHtml(state.chatId || "会话")}.jsonl。删除会同时移除向量索引。</div>`,
      confirmText: "关闭",
      onOpen: () => {
        $("#renameChatAction").addEventListener("click", async () => {
          closeModal();
          await renameCurrentChat();
        });
        $("#deleteChatAction").addEventListener("click", async () => {
          closeModal();
          await deleteCurrentChat();
        });
      },
      onConfirm: async () => closeModal(),
    });
  });
  $("#topMoreBtn").addEventListener("click", openDataModal);
  $("#managePersonaBtn").addEventListener("click", openPersonaManager);

  $("#worldList").addEventListener("click", (event: MouseEvent) => {
    const target = event.target as HTMLElement;
    if (target.closest("[data-more-list='world-entries']")) {
      expandPage("world-entries", 30);
      renderWorld();
      return;
    }
    const toggle = target.closest("[data-world-toggle]");
    if (toggle) toggleWorld(Number(toggle.dataset.worldToggle)).catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#worldEditorBtn")?.addEventListener("click", () => openWorldbookForCurrentSession());

  $("#gridBtn")?.addEventListener("click", () => {
    document.body.classList.toggle("show-grid");
    $("#gridBtn")?.classList.toggle("active", document.body.classList.contains("show-grid"));
  });

  $("#importBtn").addEventListener("click", () => $("#cardFile").click());
  $("#cardFile").addEventListener("change", async (event: Event) => {
    const target = event.target as HTMLInputElement;
    const file = target.files?.[0];
    if (!file) return;
    try {
      setStatus("导入中…");
      const result = await getJSON("api/characters/import", {
        method: "POST",
        headers: { "content-type": "image/png" },
        body: await file.arrayBuffer(),
      });
      toast(`已导入：${result.name}`);
      await loadCharacters();
      await loadSceneCatalog();
      renderSceneNav();
      await selectCharacter(result.id);
    } catch (err: unknown) {
      toast(`导入失败：${errorMessage(err)}`, true);
      setStatus("导入失败", true);
    } finally {
      (event.target as HTMLInputElement).value = "";
    }
  });

  $("#modalClose").addEventListener("click", () => closeModal());
  $("#modalCancel").addEventListener("click", () => closeModal());
  $("#modal").addEventListener("click", (event: MouseEvent) => {
    if (event.target === $("#modal")) closeModal();
  });
  $("#modalConfirm").addEventListener("click", async () => {
    if (!state.modalConfirm) return;
    const button = $("#modalConfirm");
    button.disabled = true;
    try {
      await state.modalConfirm();
      closeModal();
    } catch (err: unknown) {
      toast(errorMessage(err), true);
    } finally {
      button.disabled = false;
    }
  });
}

export function setTab(name: string) {
  state.activeTab = name;
  const panelRoot = $("#backstagePanel");
  $$<HTMLElement>(".right-tabs .tab").forEach((tab) => {
    const active = tab.dataset.tab === name;
    tab.classList.toggle("active", active);
    tab.setAttribute("aria-selected", String(active));
  });
  $$<HTMLElement>("#backstagePanel .panel").forEach((panel) => {
    panel.classList.toggle("active", panel.dataset.panel === name);
  });
  panelRoot?.classList.add("open");
  queueMicrotask(() => {
    const active = panelRoot?.querySelector<HTMLElement>(".right-tabs .tab.active")?.dataset.tab || "";
    const characterEmpty = active === "character" && !!panelRoot?.querySelector("#characterInspector > .empty-state");
    const mindEmpty = active === "mind" && !!panelRoot?.querySelector("#mindPanel > .empty-state");
    panelRoot?.classList.toggle("is-empty-tab", characterEmpty || mindEmpty);
    const budget = panelRoot?.querySelector<HTMLElement>("#characterBudgetField");
    if (budget) budget.hidden = characterEmpty;
  });
}

export async function boot() {
  installTelemetry();
  bind();
  initExpressionStyleControls();
  initComposerControls();
  initMindPanel();
  initHooks();
  initNovelMode();
  initVoice();
  initShell();
  initAdmin();
  initCreator();
  initIntermission();
  try {
    setStatus("连接中…");
    const [server, settings, usage] = await Promise.all([
      getJSON("api/server"),
      getJSON("api/settings"),
      getJSON("api/usage").catch((err: unknown) => { console.warn("可选数据读取失败，使用空值", err); return null; }),
    ]);
    state.server = server;
    state.globalSettings = settings;
    state.usage = usage;
    syncVoiceAvailability();
    setStatus(`${server.model} · 已连接`);
    await Promise.all([loadCharacters(false), loadQuickReplies(), loadPersonas(), loadRecentChats(), loadModelCatalog()]);
    // 显示正则要在第一条消息渲染前就位，否则首屏会闪一下原文。
    state.regexRules = await getJSON("api/regex-rules").catch((err: unknown) => { console.warn("可选数据读取失败，使用空列表", err); return []; });
    window.addEventListener(EVENTS.characterAvatarChanged, async (event: Event) => {
      const id = (event as CustomEvent<{ id?: string }>).detail?.id;
      if (!id) return;
      await loadCharacters(false).catch((err: unknown) => console.warn("头像刷新失败", err));
      const hasAvatar = !!state.characters.find((card) => card.id === id)?.has_avatar;
      const hasCustomAvatar = !!state.characters.find((card) => card.id === id)?.has_custom_avatar;
      const url = hasAvatar ? `api/characters/${encodeURIComponent(id)}/avatar?v=${Date.now()}` : "";
      for (const card of state.characters) {
        if (card.id === id) card.avatar_url = url;
      }
      const currentCharacter = state.character;
      if (currentCharacter && currentCharacter.id === id) {
        currentCharacter.has_avatar = hasAvatar;
        currentCharacter.has_custom_avatar = hasCustomAvatar;
        currentCharacter.avatar_url = url;
      }
      renderCharacters();
      renderAll();
      renderCharacterInspector();
    });
    window.addEventListener(EVENTS.characterAssetsChanged, async (event: Event) => {
      const id = (event as CustomEvent<{ id?: string }>).detail?.id;
      if (!id) return;
      await loadCharacters(false).catch((err: unknown) => console.warn("立绘刷新失败", err));
      const summary = state.characters.find((card) => card.id === id);
      const currentCharacter = state.character;
      if (summary && currentCharacter && currentCharacter.id === id) {
        currentCharacter.portrait_url = summary.portrait_url ?? null;
        currentCharacter.turnaround_url = summary.turnaround_url ?? null;
        renderCharacterInspector();
      }
    });
    await initScenes();
    renderServiceBadges();
    const requestedTab = new URLSearchParams(location.search).get("tab");
    if (requestedTab && ["character", "world", "memory", "mind", "preset", "tools"].includes(requestedTab)) setTab(requestedTab);
  } catch (err: unknown) {
    setStatus("连接失败", true);
    showEmptyChat("后端没有响应", "确认 dimworld-cli 正在运行，并且页面和 API 同源。");
    toast(`加载失败：${errorMessage(err)}`, true);
    renderContext();
    renderCharacterInspector();
  }
}
