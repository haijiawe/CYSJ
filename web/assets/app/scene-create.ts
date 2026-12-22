// 工作台 · 新建场景弹窗。
import { EVENTS } from "../events.ts";
import { escapeAttr, escapeHtml, html, postJSON, toast, trustedHtml } from "./api.ts";
import { state } from "./state.ts";
import { $, $$ } from "./dom.ts";
import { openModal } from "./modal.ts";

const UNBOUND = "__unbound__";
export function timestampChatId() {
  const stamp = new Date();
  const date = [
    stamp.getFullYear(),
    String(stamp.getMonth() + 1).padStart(2, "0"),
    String(stamp.getDate()).padStart(2, "0"),
  ].join("");
  const time = [
    String(stamp.getHours()).padStart(2, "0"),
    String(stamp.getMinutes()).padStart(2, "0"),
    String(stamp.getSeconds()).padStart(2, "0"),
  ].join("");
  return `chat-${date}-${time}`;
}

function sceneWorldOptions(selected: string, values: Array<[string, number]>) {
  const options = values.map(([name, count]) =>
    `<option value="${escapeAttr(name)}"${name === selected ? " selected" : ""}>${escapeHtml(count ? `${name} · ${count} 条` : name)}</option>`,
  ).join("");
  return `<option value=""${selected ? "" : " selected"}>未绑定世界</option>${options}`;
}

export function openNewSceneModal(deps: { worldValues: () => Array<[string, number]>; loadSceneCatalog: () => Promise<void>; openScene: (id: string) => Promise<void> }) {
  if (!state.characters.length) {
    toast("角色库还是空的，先让设定师生成一组，或导入角色卡", true);
    document.dispatchEvent(new CustomEvent(EVENTS.openCreator, {
      detail: { fromAgent: true, kind: "ensemble" },
    }));
    return;
  }
  const defaultWorld = state.activeWorld && state.activeWorld !== UNBOUND
    ? state.activeWorld
    : state.scene?.worldId || "";
  const actorWorld = new Map((state.actors || []).map((actor) => [actor.id, actor.world_id || null]));
  const renderCastPicker = () => {
    const picker = $("#newSceneCast");
    if (!picker) return;
    const world = $("#newSceneWorld")?.value || "";
    const previous = new Set($$("#newSceneCast input:checked").map((box) => box.value));
    // 未绑定世界的场景也只显示未绑定角色，不把别的世界角色带进来。
    const cards = state.characters.filter((card) => (actorWorld.get(card.id) || null) === (world || null));
    picker.innerHTML = cards.length
      ? html`${cards.map((card) => html`<label class="scene-cast-option">
          <input type="checkbox" data-new-scene-cast value="${card.id}"${previous.has(card.id) ? " checked" : ""}>
          <span>${card.name}</span>
        </label>`)}`
      : html`<div class="empty-state small"><span>这个世界还没有角色卡。换一个世界，或先把角色绑定到该世界。</span></div>`;
  };
  openModal({
    title: "新建场景",
    confirmText: "创建场景",
    body: html`<div class="scene-form">
      <div class="scene-form-row">
        <label class="field-input-label">模式
          <select class="field-input" id="newSceneMode">
            <option value="single">单人 · 1 位角色</option>
            <option value="group">多人 · 2 位以上角色</option>
          </select>
        </label>
        <label class="field-input-label">世界
          <select class="field-input" id="newSceneWorld">${trustedHtml(sceneWorldOptions(defaultWorld, deps.worldValues()))}</select>
        </label>
      </div>
      <label class="field-input-label">场景名
        <input class="field-input" id="newSceneName" maxlength="80" placeholder="例如：北境旅店 · 第二夜">
      </label>
      <label class="field-input-label">场景设定（可选）
        <textarea class="field-input" id="newSceneScenario" rows="3" placeholder="这一场的时间、地点、气氛和所有人已知的局势。"></textarea>
      </label>
      <div class="field-head"><span class="field-label">在场角色</span><span class="spacer"></span><span class="badge" id="newSceneCastHint">选 1 位</span></div>
      <div class="scene-cast-picker" id="newSceneCast"></div>
      <div class="modal-note">世界决定可选角色；未绑定世界只显示未绑定角色。单人场景只有 1 位在场，多人场景进入后可在输入区选择本轮发言者。</div>
    </div>`,
    onOpen: () => {
      renderCastPicker();
      const sync = () => {
        const mode = $("#newSceneMode").value;
        const hint = $("#newSceneCastHint");
        if (hint) hint.textContent = mode === "single" ? "选 1 位" : "选 2 位以上";
        if (mode !== "single") return;
        const checked = $$("#newSceneCast input:checked");
        if (checked.length > 1) checked[0].checked = false;
      };
      $("#newSceneMode").addEventListener("change", sync);
      $("#newSceneWorld").addEventListener("change", () => {
        renderCastPicker();
        sync();
      });
      $("#newSceneCast").addEventListener("change", () => {
        if ($("#newSceneMode").value !== "single") return;
        const checked = $$("#newSceneCast input:checked");
        if (checked.length > 1) checked[0].checked = false;
      });
      sync();
    },
    onConfirm: async () => {
      const mode = $("#newSceneMode").value;
      const name = $("#newSceneName").value.trim();
      const world = $("#newSceneWorld").value || null;
      const scenario = $("#newSceneScenario").value.trim() || null;
      const members = $$("#newSceneCast input:checked").map((box) => box.value);
      if (!name) throw new Error("先写一个场景名");
      if (mode === "single" && members.length !== 1) throw new Error("单人场景只能选 1 位角色");
      if (mode === "group" && members.length < 2) throw new Error("多人场景至少选 2 位角色");
      const saved = await postJSON("api/groups", {
        name,
        members,
        scene_name: name,
        world_id: world,
        scenario,
        speaker_strategy: "manual",
        generation_mode: "swap",
      });
      await postJSON(`api/groups/${encodeURIComponent(saved.id)}/chats`, { chat_id: timestampChatId() });
      await deps.loadSceneCatalog();
      const scene = state.scenes.find((item) => item.type === "group" && item.group?.id === saved.id);
      if (scene) {
        state.activeWorld = scene.worldId || UNBOUND;
        localStorage.setItem("Dimworld.world", state.activeWorld);
        await deps.openScene(scene.id);
      }
      toast(`已创建${mode === "single" ? "单人" : "多人"}场景：${name}`);
    },
  });
}


