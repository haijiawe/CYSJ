// 工作台 · 小说场景沉淀与进入下一场。
import { errorMessage, escapeHtml, postJSON, toast } from "./api.ts";
import { $ } from "./dom.ts";
import { closeModal, openModal } from "./modal.ts";
import { state } from "./state.ts";
import type { GroupRecord, WorldEntry } from "./types.ts";

export interface DistillOptions {
  auto?: boolean;
  nextTitle?: string;
  title?: string;
  confirmText?: string;
  onSkip?: () => void;
  onError?: () => void;
  onDone?: () => void;
  [key: string]: unknown;
}

export interface SceneNovelActionsDeps {
  rebuildScenes: () => void;
  renderSceneNav: () => void;
  openScene: (sceneId: string) => Promise<unknown>;
}

export function createSceneNovelActions(deps: SceneNovelActionsDeps) {
  const { rebuildScenes, renderSceneNav, openScene } = deps;
async function distillScene(
  groupArg: GroupRecord | undefined = state.scene?.group,
  chatIdArg = state.groupChatId || "",
  options: DistillOptions = {},
) {
  const group = groupArg;
  if (!group) {
    toast("当前不是小说场景，不能做本场沉淀", true);
    options.onError?.();
    return;
  }
  const button = $("#distillSceneBtn");
  if (button) button.disabled = true;
  try {
    const messageCount = Array.isArray(state.groupChat?.messages) ? state.groupChat.messages.length : 0;
    const result = await postJSON<{ entries?: WorldEntry[]; dropped?: number }>(`api/groups/${encodeURIComponent(group.id)}/novel/distill`, {
      chat_id: chatIdArg || "",
    });
    const entries: WorldEntry[] = Array.isArray(result.entries) ? result.entries : [];
    if (!entries.length) {
      toast("本场没有提取到有证据的新事实");
      options.onDone?.();
      return;
    }
    const nextLabel = options.nextTitle ? `跳过，进入「${escapeHtml(options.nextTitle)}」` : "";
    const skip = options.onSkip && nextLabel
      ? `<button class="continue-btn" type="button" data-skip-distill>${nextLabel}</button>`
      : "";
    const body = `<div class="novel-facts">
      <p class="creator-note">${options.auto ? "这一场已经结束，先自动提取了候选；" : ""}只写对话里能指回原句的事实；取消勾选就不写入。${result.dropped ? ` 另有 ${result.dropped} 条缺证据已丢弃。` : ""}</p>
      ${entries.map((entry, index) => `<label class="novel-fact-row">
        <input type="checkbox" data-fact-pick="${index}" checked>
        <span>
          <b>${escapeHtml(entry.comment || "未命名事实")}</b>
          <i>${escapeHtml(entry.kind || "event")}${Array.isArray(entry.keys) && entry.keys.length ? ` · ${escapeHtml(entry.keys.join(" / "))}` : ""}</i>
          <em>${escapeHtml(entry.content || "")}</em>
          <small>依据：${escapeHtml(entry.evidence || "")}</small>
        </span>
      </label>`).join("")}
      ${skip ? `<div class="novel-fact-skip">${skip}</div>` : ""}
    </div>`;
    openModal({
      title: options.title || "本场沉淀 · 预览",
      body,
      confirmText: options.confirmText || "写入世界书",
      onOpen: () => {
        $("#modalBody [data-skip-distill]")?.addEventListener("click", () => {
          closeModal();
          options.onSkip?.();
        });
      },
      onConfirm: async () => {
        const picked = [...document.querySelectorAll("#modalBody [data-fact-pick]:checked")]
          .map((box) => Number(box.dataset.factPick))
          .filter((index) => Number.isInteger(index) && entries[index]);
        if (!picked.length) throw new Error("至少勾选一条要写入的事实");
        const applied = await postJSON<{ added?: number; updated?: number; message_count?: number | null }>(`api/groups/${encodeURIComponent(group.id)}/novel/distill/apply`, {
          entries: picked.map((index) => entries[index]),
          message_count: messageCount,
        });
        group.metadata = group.metadata || {};
        group.metadata.novel = group.metadata.novel || {};
        group.metadata.novel.facts_synced_at_ms = Date.now();
        group.metadata.novel.facts_synced_message_count = Number(applied.message_count ?? messageCount);
        toast(`已写入世界书：新增 ${applied.added || 0} 条，补充 ${applied.updated || 0} 条`);
        options.onDone?.();
      },
    });
  } catch (err: unknown) {
    toast(errorMessage(err), true);
    options.onError?.();
  } finally {
    if (button) button.disabled = false;
  }
}

async function goNextScene() {
  const group = state.scene?.group;
  if (!group) {
    toast("当前不是小说场景，没有章节顺序可推进", true);
    return;
  }
  const button = $("#nextSceneBtn");
  if (button) button.disabled = true;
  try {
    const result = await postJSON(`api/groups/${encodeURIComponent(group.id)}/next-scene`, {});
    const saved = (state.groups || []).find((item) => item.id === group.id);
    if (saved) {
      saved.metadata = saved.metadata || {};
      saved.metadata.novel = saved.metadata.novel || {};
      saved.metadata.novel.completed_at_ms = result.current?.completed_at_ms || Date.now();
    }
    rebuildScenes();
    const finish = async () => {
      if (!result.next) {
        renderSceneNav();
        toast("这一场已走完，本世界暂时没有下一场");
        return;
      }
      const next = result.next;
      const enterNext = async () => {
        toast(`进入下一场：${next.title || next.name}`);
        await openScene(`group:${next.id}`);
      };
      const suggestion = String(next.suggestion || "").trim();
      if (suggestion) {
        openModal({
          title: `下一场：${next.title || next.name}`,
          body: `<div class="novel-facts"><p class="creator-note">下一场剧情建议</p><p>${escapeHtml(suggestion)}</p></div>`,
          confirmText: "进入下一场",
          onConfirm: enterNext,
        });
        return;
      }
      await enterNext();
    };
    const novel = saved?.metadata?.novel || group.metadata?.novel || {};
    const messages = Array.isArray(state.groupChat?.messages) ? state.groupChat.messages : [];
    const syncedCount = Number(novel.facts_synced_message_count || 0);
    const needsDistill = messages.length > 1 && (!novel.facts_synced_at_ms || messages.length > syncedCount);
    if (needsDistill) {
      await distillScene(group, state.groupChatId || "", {
        auto: true,
        title: "本场结束 · 沉淀预览",
        confirmText: result.next ? "写入并进入下一场" : "写入世界书",
        nextTitle: result.next?.title || result.next?.name || "",
        onDone: finish,
        onSkip: finish,
        onError: finish,
      });
      return;
    }
    await finish();
  } catch (err: unknown) {
    toast(errorMessage(err), true);
  } finally {
    if (button) button.disabled = false;
  }
}


  return { distillScene, goNextScene };
}