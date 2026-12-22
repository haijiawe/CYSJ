// 工作台 · 群聊单条消息操作：编辑、删除、隐藏与重新生成。
import { clampText, escapeHtml, getJSON, postJSON, toast } from "./api.ts";
import { $ } from "./dom.ts";
import { messageText } from "./format.ts";
import { state } from "./state.ts";
import type { MessageWriteResponse } from "./types.ts";
import { openModal } from "./modal.ts";
import { patchMessageRow } from "./messages.ts";

export interface SceneMessageActionDeps {
  loadGroupChat: (...args: any[]) => Promise<unknown>;
  renderGroupMessages: (opts?: { keepScroll?: boolean }) => void;
  sendSceneMessage: (kind?: string, speakerId?: string) => Promise<void>;
}

export function createSceneMessageActions(deps: SceneMessageActionDeps) {function groupChatPath() {
  const group = state.scene?.group;
  if (!group || !state.groupChatId) throw new Error("当前没有打开群聊会话");
  return `api/groups/${encodeURIComponent(group.id)}/chats/${encodeURIComponent(state.groupChatId)}`;
}

/** 群聊一条改动的回执：只替换这一条，不重拉整个窗口。 */
function applyGroupWritten(index: number, written: MessageWriteResponse) {
  const at = index - state.groupChatBase;
  if (written.message && at >= 0 && state.groupChat?.messages?.[at]) {
    state.groupChat.messages[at] = written.message;
  }
  if (typeof written.total === "number") state.groupChatTotal = written.total;
  // 只重画这一行；行不在窗口里（用户已经往上翻走了）才退化成整表重绘。
  if (!written.message || !patchMessageRow(index, written.message)) {
    deps.renderGroupMessages({ keepScroll: true });
  }
}

async function groupMessageAction(action: string, index: number) {
  const group = state.scene?.group;
  const at = index - state.groupChatBase;
  const current = at >= 0 ? state.groupChat?.messages?.[at] : undefined;
  if (!current) return;
  if (action === "edit") {
    if (!current.is_user) return;
    openModal({
      title: "编辑群聊消息",
      body: '<textarea class="field-input" id="modalEditor" rows="10"></textarea><div class="modal-note">只改这一条消息；会直接保存到群聊文件，并同步当前候选。</div>',
      confirmText: "保存",
      onOpen: () => { $("#modalEditor").value = messageText(current); },
      onConfirm: async () => {
        const value = $("#modalEditor").value.trim();
        if (!value) throw new Error("消息不能为空");
        const written = await getJSON<MessageWriteResponse>(`${groupChatPath()}/messages/${index}`, {
          method: "PATCH",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ mes: value }),
        });
        applyGroupWritten(index, written);
        toast("群聊消息已更新");
      },
    });
    return;
  }
  if (action === "delete") {
    openModal({
      title: "删除群聊消息",
      body: `<div>确定删除这条消息吗？</div><div class="modal-note">${escapeHtml(clampText(messageText(current), 160))}</div>`,
      confirmText: "删除",
      danger: true,
      onConfirm: async () => {
        await getJSON(`${groupChatPath()}/messages/${index}`, { method: "DELETE" });
        if (at >= 0) state.groupChat?.messages?.splice(at, 1);
        // 删掉窗格里的一条后尾巴会空一格，重新拉一页把最后几条补齐。
        if (group) await deps.loadGroupChat(group.id, state.groupChatId, { render: false });
        deps.renderGroupMessages();
        toast("群聊消息已删除");
      },
    });
    return;
  }
  if (action === "hide") {
    const written = await getJSON<MessageWriteResponse>(`${groupChatPath()}/messages/${index}`, {
      method: "PATCH",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        mes: String(current.mes || ""),
        hidden: !current.extra?.dimworld_hidden,
      }),
    });
    applyGroupWritten(index, written);
    toast(current.extra?.dimworld_hidden ? "已取消隐藏" : "已隐藏，不进入上下文");
    return;
  }
  if (action === "regenerate") {
    openModal({
      title: "重新生成群聊发言",
      body: "<div>会删除这条发言以及它后面的群聊消息，然后让同一位角色重新接话。</div><div class=\"modal-note\">删除后无法撤销；想让角色换一种说法，请确认后重新生成。</div>",
      confirmText: "重新生成",
      danger: true,
      onConfirm: async () => {
        const speakerId = current?.extra?.speaker_id || state.sceneSpeakerId;
        await postJSON(`${groupChatPath()}/rollback`, { message_index: index });
        // 回滚会把窗口尾部整段截掉，重新拉一页再继续生成。
        if (group) await deps.loadGroupChat(group.id, state.groupChatId, { render: false });
        deps.renderGroupMessages();
        await deps.sendSceneMessage("continue", speakerId);
      },
    });
  }
}


  return { groupMessageAction };
}
