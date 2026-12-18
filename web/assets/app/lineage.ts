// 工作台 · 分支谱系面板
//
// 数据来自 `GET /api/characters/{id}/chat-lineage`：每个会话一个节点，带
// `parent`（父会话）和 `branch_at`（从父会话第几条分出，0 起算）。
// 树怎么排见 `lineage-tree.ts`；这里只管取数和点击切会话。
import { errorMessage, getJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { loadChat } from "./chats.ts";
import { closeModal, openModal } from "./modal.ts";
import { renderLineageHtml, type LineageNode } from "./lineage-tree.ts";

export type { LineageNode };
export { renderLineageHtml };

/** 打开谱系面板；点某个会话名就切过去。 */
export async function openLineagePanel() {
  const character = state.character;
  if (!character) {
    toast("先从左边选一张角色卡", true);
    return;
  }
  let nodes: LineageNode[] = [];
  try {
    nodes = await getJSON<LineageNode[]>(`/api/characters/${encodeURIComponent(character.id)}/chat-lineage`);
  } catch (err) {
    toast(errorMessage(err), true);
    return;
  }
  const roots = nodes.filter((node) => !node.parent).length;
  openModal({
    title: `分支谱系 · ${character.name}`,
    wide: true,
    body: `<div class="modal-scroll-panel"><div class="lineage-hint">共 ${nodes.length} 条会话、${roots} 条主线；子会话按分叉点缩进，点击名字切过去，原来的线不会被动。</div>${renderLineageHtml(nodes, state.chatId)}</div>`,
    confirmText: "关闭",
    onConfirm: () => {},
    onOpen: () => {
      // 用 onclick 而不是 addEventListener：弹层容器是复用的，反复打开时
      // addEventListener 会越叠越多，点一次会话会连续切好几次。
      $("#modalBody").onclick = (event: MouseEvent) => {
        const target = (event.target as HTMLElement | null)?.closest("[data-lineage-chat]");
        if (!target) return;
        const chatId = (target as HTMLElement).dataset.lineageChat || "";
        if (!chatId || chatId === state.chatId) return;
        closeModal(true);
        loadChat(character.id, chatId).catch((err: unknown) => toast(errorMessage(err), true));
      };
    },
  });
}