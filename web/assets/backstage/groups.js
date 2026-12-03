// 群聊后台控制器：只保留入口事件分发，数据、记忆、会话和生成分别在同目录模块。
import { render } from "./groups-view.js";
import { clearPublishedGroupSession } from "./groups-context.js";
import { loadChat, loadChats, reload } from "./groups-data.js";
import {
  addGroupMemory,
  extractGroupMemory,
  loadGroupMemory,
  summarizeGroupMemory,
} from "./groups-memory.js";
import {
  createChat,
  deleteChat,
  deleteGroup,
  exportChat,
  importChat,
  importGroup,
  indexGroupVectors,
  newChat,
  renameChat,
  saveChatSettings,
  saveGroup,
} from "./groups-admin.js";
import {
  autoContinue,
  insertGroupNarration,
  previewGroupContext,
  sendGroup,
  sendGroupScene,
} from "./groups-chat.js";

export { reload };

export function mount(root, state) {
  root.addEventListener("click", async (event) => {
    const chatAction = event.target.closest("[data-chat-action]");
    if (chatAction) {
      if (chatAction.dataset.chatAction === "rename") await renameChat(root, state);
      if (chatAction.dataset.chatAction === "delete") await deleteChat(root, state);
      if (chatAction.dataset.chatAction === "export") exportChat(state);
      if (chatAction.dataset.chatAction === "import") importChat(root, state);
      return;
    }
    const groupRow = event.target.closest("[data-group-id]");
    if (groupRow) {
      state.selectedGroup = groupRow.dataset.groupId;
      state.groupDraft = structuredClone(state.groups.find((g) => g.id === state.selectedGroup));
      state.selectedGroupChat = "";
      state.groupChat = null;
      clearPublishedGroupSession();
      await loadChats(root, state);
      await loadGroupMemory(root, state);
      return;
    }
    const chatRow = event.target.closest("[data-group-chat]");
    if (chatRow) {
      state.newChatDraft = null;
      state.selectedGroupChat = chatRow.dataset.groupChat;
      await loadChat(root, state);
      return;
    }
    const action = event.target.closest("[data-action]")?.dataset.action;
    if (action === "new-group") {
      state.selectedGroup = "";
      state.selectedGroupChat = "";
      state.groupChat = null;
      clearPublishedGroupSession();
      state.groupMemory = { shared: [], members: {} };
      state.groupDraft = {
        id: "", name: "新群聊", members: [], avatar: null, speaker_strategy: "manual",
        member_config: {}, disabled_members: [], allow_self_responses: true,
        auto_mode_delay_ms: 0, generation_mode: "swap",
        generation_mode_join_prefix: "", generation_mode_join_suffix: "",
        fav: false, hide_muted_sprites: false, chat_id: null, chats: [],
        world_id: null, scene_name: null, scenario: null, metadata: {},
      };
      render(root, state);
    }
    if (action === "save-group") await saveGroup(root, state);
    if (action === "delete-group") await deleteGroup(root, state);
    if (action === "import-group") importGroup(root, state);
    if (action === "new-chat") await newChat(root, state);
    if (action === "create-chat") await createChat(root, state);
    if (action === "cancel-new-chat") {
      state.newChatDraft = null;
      render(root, state);
    }
    if (action === "save-group-chat-settings") await saveChatSettings(root, state);
    if (action === "index-group-vectors") await indexGroupVectors(root, state);
    if (action === "send-group") await sendGroup(root, state);
    if (action === "send-group-scene") await sendGroupScene(root, state);
    if (action === "insert-narration") await insertGroupNarration(root, state);
    if (action === "preview-context") await previewGroupContext(root, state);
    if (action === "auto-continue") await autoContinue(root, state);
    if (action === "add-group-memory") await addGroupMemory(root, state);
    if (action === "add-member-memory") {
      const member = root.querySelector("[data-group-memory-member]")?.value || "";
      if (member) await addGroupMemory(root, state, member);
    }
    if (action === "summarize-group-memory") await summarizeGroupMemory(root, state, "");
    if (action === "summarize-member-memory") {
      const member = root.querySelector("[data-group-memory-member]")?.value || "";
      if (member) await summarizeGroupMemory(root, state, member);
    }
    if (action === "extract-group-memory") await extractGroupMemory(root, state, "");
    if (action === "extract-member-memory") {
      const member = root.querySelector("[data-group-memory-member]")?.value || "";
      if (member) await extractGroupMemory(root, state, member);
    }
  });
  reload(root, state);
}
