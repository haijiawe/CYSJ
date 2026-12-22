// 工作台 · 场景旁白：手动 system 旁白、独立旁白 Agent 生成与首拍自动铺旁白。
import { errorMessage, postJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { composerPerspective } from "./composer-controls.ts";

export interface SceneNarrationDeps {
  loadGroupChat: (...args: any[]) => Promise<unknown>;
  newSceneChat: () => Promise<unknown>;
  getComposerText: () => string;
  clearComposer: () => void;
}

export function createSceneNarration(deps: SceneNarrationDeps) {
  function groupChatPath() {
    const group = state.scene?.group;
    if (!group || !state.groupChatId) throw new Error("当前没有打开群聊会话");
    return `api/groups/${encodeURIComponent(group.id)}/chats/${encodeURIComponent(state.groupChatId)}`;
  }
async function insertSceneNarration() {
  const scene = state.scene;
  const group = scene?.group;
  if (!scene || !group) return;
  if (!state.groupChatId) {
    await deps.newSceneChat();
    if (!state.groupChatId) return;
  }
  const text = deps.getComposerText().trim();
  // 输入框为空时，点「旁白」交给独立旁白 Agent 写当前画面；
  // 输入框有内容时仍然保持原来的手动 system 旁白。
  if (!text) {
    await generateSceneNarration();
    return;
  }
  try {
    await postJSON(
      `api/groups/${encodeURIComponent(group.id)}/chats/${encodeURIComponent(state.groupChatId)}/messages/system`,
      { text },
    );
    deps.clearComposer();
    await deps.loadGroupChat(group.id, state.groupChatId);
    toast("旁白已插入");
  } catch (err: unknown) {
    toast(`插入旁白失败：${errorMessage(err)}`, true);
  }
}

function currentNarratorSceneKey() {
  return state.scene?.group?.scene_name
    || state.scene?.group?.name
    || state.scene?.name
    || "";
}

function hasSceneNarrator() {
  const key = currentNarratorSceneKey();
  // 窗口前面还有消息：说明这个场景早就开演了，不能因为窗口里看不到开场旁白
  // 就再补一条。
  if (state.groupChatBase > 0) return true;
  return (state.groupChat?.messages || []).some((msg) => {
    if (msg.extra?.narrator !== true) return false;
    const tagged = msg.extra?.scene || "";
    return !tagged || tagged === key;
  });
}

async function requestSceneNarration(focus: string) {
  const group = state.scene?.group;
  if (!group || !state.groupChatId) return false;
  try {
    await postJSON(`${groupChatPath()}/narrate`, {
      focus: focus || null,
      perspective: composerPerspective(),
    });
    await deps.loadGroupChat(group.id, state.groupChatId);
    return true;
  } catch (err: unknown) {
    console.warn("旁白生成失败", err);
    return false;
  }
}

async function generateSceneNarration() {
  if (!state.scene?.group || state.narrating) return;
  if (!state.groupChatId) {
    await deps.newSceneChat();
    if (!state.groupChatId) return;
  }
  const focus = deps.getComposerText().trim();
  state.narrating = true;
  let ok = false;
  try {
    ok = await requestSceneNarration(focus);
  } finally {
    state.narrating = false;
  }
  toast(ok ? "旁白已生成" : "旁白没有生成，角色仍可继续", !ok);
}

function shouldAutoNarrate() {
  const castCount = state.scene?.castIds?.length || 0;
  if (state.sceneMode !== "group" || castCount < 2 || !state.groupChat) return false;
  if (hasSceneNarrator()) return false;
  // 只在场景第一拍自动铺旁白；老会话已经演到一半时不补旁白，避免突然插入。
  const turnsInScene = Number(
    state.groupChat?.header?.chat_metadata?.dimworld_director?.turns_in_scene || 0,
  );
  const userTurns = (state.groupChat?.messages || []).filter((msg) => msg.is_user).length;
  return turnsInScene === 0 && userTurns <= 1;
}


  return { insertSceneNarration, generateSceneNarration, requestSceneNarration, shouldAutoNarrate };
}