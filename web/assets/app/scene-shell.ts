// 工作台 · 场景侧栏事件绑定与舞台清空。
import { errorMessage, toast } from "./api.ts";
import { state } from "./state.ts";
import { EVENTS } from "../events.ts";
import { $ } from "./dom.ts";
import { expandPage } from "./list-paging.ts";
import { loadChat } from "./chats.ts";
import { renderAll } from "./render.ts";
import { mergeDuplicates } from "./scene-duplicates.ts";
import { openNewSceneModal } from "./scene-create.ts";
import { SCENE_KEY, WORLD_KEY, visibleScenes, renderSceneNav, renderSceneList, renderSceneCast, renderSceneChats, renderSpeakerSelect } from "./scene-render.ts";

export interface SceneShellDeps {
  openScene: (sceneId: string, options?: { render?: boolean }) => Promise<void>;
  worldValues: () => Array<[string, number]>;
  loadSceneCatalog: () => Promise<void>;
  goNextScene: () => Promise<void>;
  distillScene: () => Promise<void>;
  newSceneChat: () => Promise<void>;
  loadGroupChat: (groupId: string, chatId: string) => Promise<void>;
}

export function createSceneShell(deps: SceneShellDeps) {
  const { openScene, worldValues, loadSceneCatalog, goNextScene: runNextScene, distillScene: runDistillScene, newSceneChat, loadGroupChat } = deps;
  let navigationBound = false;
function bindSceneNav() {
  if (navigationBound) return;
  navigationBound = true;
  $("#worldSelect")?.addEventListener("change", async (event: Event) => {
    state.activeWorld = (event.target as HTMLSelectElement).value;
    localStorage.setItem(WORLD_KEY, state.activeWorld);
    const scenes = visibleScenes();
    const currentScene = state.scene;
    if (currentScene && !scenes.some((scene) => scene.id === currentScene.id)) {
      if (scenes.length) await openScene(scenes[0].id);
      else clearSceneStage();
    }
    renderSceneNav();
  });
  $("#sceneList")?.addEventListener("click", (event: Event) => {
    const target = event.target;
    if (!(target instanceof Element)) return;
    if (target.closest("[data-more-list='scenes']")) {
      expandPage("scenes", 20);
      renderSceneList();
      return;
    }
    const button = target.closest<HTMLElement>("[data-scene-id]");
    if (!button) return;
    openScene(button.dataset.sceneId || "").catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#newSceneBtn")?.addEventListener("click", () => openNewSceneModal({ worldValues, loadSceneCatalog, openScene }));
  $("#sceneDupesBtn")?.addEventListener("click", () => {
    mergeDuplicates().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#nextSceneBtn")?.addEventListener("click", () => {
    runNextScene().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#distillSceneBtn")?.addEventListener("click", () => {
    runDistillScene().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#newSceneChatBtn")?.addEventListener("click", () => {
    newSceneChat().catch((err: unknown) => toast(errorMessage(err), true));
  });
  $("#sceneChatList")?.addEventListener("click", (event: Event) => {
    const target = event.target;
    if (!(target instanceof Element)) return;
    const button = target.closest<HTMLElement>("[data-scene-chat]");
    const scene = state.scene;
    if (!button || !scene) return;
    const chatId = button.dataset.sceneChat || "";
    if (state.sceneMode === "group") {
      if (!scene.group) return;
      loadGroupChat(scene.group.id, chatId).catch((err: unknown) => toast(errorMessage(err), true));
    } else {
      loadChat(state.character!.id, chatId).catch((err: unknown) => toast(errorMessage(err), true));
    }
  });
  $("#sceneSpeaker")?.addEventListener("change", (event: Event) => {
    state.sceneSpeakerId = (event.target as HTMLSelectElement).value || "";
    renderSceneCast();
  });
  $("#worldBookBtn")?.addEventListener("click", () => {
    document.querySelector('[data-tab-jump="world"]')?.click();
  });
  document.addEventListener(EVENTS.chatLoaded, () => {
    renderSceneChats();
    renderSpeakerSelect();
  });
  document.addEventListener(EVENTS.sceneChatsChanged, () => {
    renderSceneChats();
  });
  document.addEventListener(EVENTS.sceneChanged, () => {
    renderSceneNav();
  });
  document.addEventListener(EVENTS.switchScene, (event: Event) => {
    const sceneId = (event as CustomEvent<{ id?: string }>).detail?.id;
    if (!sceneId) return;
    openScene(sceneId).catch((err: unknown) => toast(errorMessage(err), true));
  });
}

function clearSceneStage() {
  state.scene = null;
  state.sceneMode = "single";
  state.sceneChats = [];
  state.sceneSpeakerId = "";
  state.character = null;
  state.actor = null;
  state.worldEntries = [];
  state.chats = [];
  state.chat = null;
  state.chatId = null;
  state.groupChat = null;
  state.groupChatId = "";
  state.chatReady = false;
  state.chatSettings = {};
  state.context = null;
  localStorage.removeItem(SCENE_KEY);
  renderSceneNav();
  renderAll();
}


  return { bindSceneNav, clearSceneStage };
}