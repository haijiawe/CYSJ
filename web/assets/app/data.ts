// 工作台 · 备份、导入导出、Persona 与首屏数据加载
import { errorMessage, deleteJSON,
  downloadFile,
  escapeAttr,
  escapeHtml,
  getJSON,
  postJSON,
  putJSON,
  toast, } from "./api.ts";
import { state } from "./state.ts";
import { $, $$ } from "./dom.ts";
import { chatPath } from "./format.ts";
import { renderPreset } from "./generation-config.ts";
import { renderPersona } from "./settings.ts";
import { loadCharacters } from "./characters.ts";
import { loadChat, loadRecentChats, toggleHiddenChat } from "./chats.ts";
import { renderQuickStrip } from "./render.ts";
import { closeModal, openModal } from "./modal.ts";
import { askConfirm, askText } from "./dialogs.ts";
import { exportWorldPackage, importWorldPackageFile } from "./world-package.ts";
import type { Persona } from "./types.ts";

interface BackupRecord {
  id: string;
  label?: string;
  files?: number;
  bytes?: number;
  [key: string]: unknown;
}

export function downloadFrom(path: string, filename: string) {
  downloadFile(path, filename).catch((err: unknown) => toast(`下载失败：${errorMessage(err)}`, true));
}

export async function createBackupNow() {
  const label = await askText({
    title: "新建备份",
    message: "备份备注（可留空）",
    defaultValue: "manual",
    placeholder: "manual",
    confirmLabel: "开始备份",
  });
  if (label === null) return;
  try {
    const result = await postJSON("api/backups", { label: label.trim() || "manual" });
    const backup = result.backup || {};
    toast(`备份完成：${backup.files ?? 0} 个文件`);
  } catch (err: unknown) { toast(`备份失败：${errorMessage(err)}`, true); }
}

export function openBackupList() {
  getJSON<{ backups?: BackupRecord[] }>("api/backups").then((data) => {
    const backups = data.backups || [];
    openModal({
      title: "本地备份",
      body: backups.length
        ? `<div class="backup-list">${backups.map((backup) => `<div class="backup-row">
              <div><b>${escapeHtml(backup.label || backup.id)}</b><small>${escapeHtml(backup.id)} · ${backup.files} 文件 · ${Math.round(Number(backup.bytes || 0) / 1024)} KB</small></div>
              <div class="backup-actions">
                <button type="button" class="ghost-btn" data-restore-backup="${escapeAttr(backup.id)}">恢复</button>
                <button type="button" class="ghost-btn danger" data-delete-backup="${escapeAttr(backup.id)}">删除</button>
              </div>
            </div>`).join("")}</div>`
        : '<div class="empty-state small"><span>还没有本地备份。创建备份会复制本机数据目录（不含旧备份）。</span></div>',
      confirmText: "关闭",
      onOpen: () => {
        $$("[data-restore-backup]").forEach((button) => {
          button.addEventListener("click", async () => {
            const id = button.dataset.restoreBackup;
            if (!(await askConfirm(`恢复备份「${id}」会覆盖当前所有数据，继续？`, { title: "恢复备份", confirmLabel: "继续" }))) return;
            if (!(await askConfirm("恢复前会自动创建 restore-safety 备份，但仍会覆盖当前角色/聊天/记忆。确定恢复？", { title: "再次确认", confirmLabel: "确定恢复" }))) return;
            try {
              button.disabled = true;
              await postJSON(`api/backups/${encodeURIComponent(id || "")}/restore`, { confirm: true });
              closeModal();
              toast("备份已恢复，正在重新加载");
              await loadCharacters();
              await loadRecentChats();
            } catch (err: unknown) {
              toast(`恢复失败：${errorMessage(err)}`, true);
            } finally {
              button.disabled = false;
            }
          });
        });
        $$("[data-delete-backup]").forEach((button) => {
          button.addEventListener("click", async () => {
            const id = button.dataset.deleteBackup;
            if (!(await askConfirm(`删除备份「${id}」？`, { title: "删除备份", confirmLabel: "删除" }))) return;
            try {
              await deleteJSON(`api/backups/${encodeURIComponent(id || "")}`);
              button.closest(".backup-row")?.remove();
              toast("备份已删除");
            } catch (err: unknown) { toast(errorMessage(err), true); }
          });
        });
      },
      onConfirm: async () => closeModal(),
    });
  }).catch((err: unknown) => toast(errorMessage(err), true));
}

export function importChatFile() {
  const input = document.createElement("input");
  input.type = "file";
  input.accept = ".jsonl,.json,application/json";
  input.onchange = async () => {
    const file = input.files?.[0];
    if (!file || !state.character) return;
    const target = await askText({
      title: "导入会话",
      message: "导入为新会话 ID（不要覆盖正在聊的会话）",
      defaultValue: `imported-${Date.now()}`,
      confirmLabel: "导入",
    });
    if (!target) return;
    const id = target;
    const body = await file.arrayBuffer();
    try {
      await getJSON(`api/chats/${encodeURIComponent(state.character!.id)}/${encodeURIComponent(id)}/import?overwrite=false`, {
        method: "POST",
        headers: { "content-type": "application/octet-stream" },
        body,
      });
    } catch (err: unknown) {
      if (!(await askConfirm(`导入失败：${errorMessage(err)}\n如果目标已存在，是否覆盖它？`, { title: "导入失败", confirmLabel: "覆盖导入" }))) return;
      await getJSON(`api/chats/${encodeURIComponent(state.character!.id)}/${encodeURIComponent(id)}/import?overwrite=true`, {
        method: "POST",
        headers: { "content-type": "application/octet-stream" },
        body,
      });
    }
    toast(`聊天已导入：${id}`);
    await loadChat(state.character!.id, id);
  };
  input.click();
}

export function importCharacterJson() {
  const input = document.createElement("input");
  input.type = "file";
  input.accept = ".json,application/json";
  input.onchange = async () => {
    const file = input.files?.[0];
    if (!file) return;
    try {
      const text = await file.text();
      await getJSON("api/characters/import-json", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: text,
      });
      toast("角色 JSON 已导入");
      await loadCharacters();
    } catch (err: unknown) { toast(`导入失败：${errorMessage(err)}`, true); }
  };
  input.click();
}

export function openPersonaManager() {
  const rows = (state.personas || []).map((persona) => ({ ...persona }));
  const rowHtml = (persona: Persona) => `<div class="persona-row" data-persona-row>
      <label>ID<input data-persona-field="id" value="${escapeAttr(persona.id)}" placeholder="lyra-player"></label>
      <label>名称<input data-persona-field="name" value="${escapeAttr(persona.name)}" placeholder="旅人"></label>
      <label class="wide">描述<textarea data-persona-field="description" rows="3" placeholder="身份、立场、说话方式……">${escapeHtml(persona.description)}</textarea></label>
      <button type="button" class="manage-icon" data-remove-persona title="删除">×</button>
    </div>`;
  const bodyFor = () => `<div class="persona-editor">${rows.map(rowHtml).join("")}</div>
      <div class="chat-action-row"><button type="button" class="ghost-btn" id="addPersonaRow">新增 Persona</button></div>
      <div class="modal-note">Persona 是跨会话复用的身份；选中后会覆盖会话里手填的显示名和描述。最多 20 个。</div>`;
  const collectRows = () => {
    const modal = $("#modalBody");
    if (!modal) return [];
    return $$("[data-persona-row]", modal).map((row) => ({
      id: $("[data-persona-field=id]", row).value.trim(),
      name: $("[data-persona-field=name]", row).value.trim(),
      description: $("[data-persona-field=description]", row).value.trim(),
    })).filter((persona) => persona.id || persona.name || persona.description);
  };
  openModal({
    title: "Persona 管理",
    body: bodyFor(),
    confirmText: "保存",
    onOpen: () => {
      $("#modalBody").onclick = (event: MouseEvent) => {
        if (!(event.target instanceof Element)) return;
        const remove = event.target.closest("[data-remove-persona]");
        if (remove) {
          remove.closest("[data-persona-row]")?.remove();
        }
        if ((event.target as HTMLElement).id === "addPersonaRow") {
          const current = collectRows();
          rows.length = 0;
          rows.push(...current, { id: `persona-${Date.now()}`, name: "", description: "" });
          $("#modalBody").innerHTML = bodyFor();
        }
      };
    },
    onConfirm: async () => {
      const items = collectRows();
      if (!items.length) throw new Error("至少保留一个 Persona");
      await putJSON("api/personas", items);
      state.personas = items;
      toast("Persona 已保存");
      renderPreset();
    },
  });
}

export function openDataModal() {
  const hasChat = Boolean(state.character && state.chatId);
  const hasCharacter = Boolean(state.character?.id);
  const localStats: Array<[string, number]> = [
    ["角色卡", state.characters.length],
    ["世界书", state.worlds.length],
    ["场景", state.scenes.length],
    ["群像", state.groups.length],
  ];
  const worldNames = (state.worlds || [])
    .map((item: { name?: string }) => String(item.name || "").trim())
    .filter(Boolean);
  const selectedWorld = worldNames.includes(state.activeWorld) ? state.activeWorld : (worldNames[0] || "");
  const dataDir = String((state.server as { data_dir?: string } | null)?.data_dir || "").trim();
  const worldOptions = worldNames.map((name) => `<option value="${escapeAttr(name)}" ${name === selectedWorld ? "selected" : ""}>${escapeHtml(name)}</option>`).join("");
  openModal({
    title: "本地数据与备份",
    body: `
        <div class="data-trust">
          <div class="data-trust-head"><span class="data-trust-kicker">本地优先</span><strong>内容只保存在这台电脑</strong></div>
          <p>角色卡、聊天、记忆和世界书都保存在本机数据目录；备份与导出由你亲手保存，不经过云端。</p>
          <div class="data-trust-stats">${localStats.map(([label, count]) => `<span><b>${count}</b>${label}</span>`).join("")}</div>
          <div class="data-path-row">
            <div class="data-path-copy"><span>本机数据位置</span><code id="dataDirPath">${escapeHtml(dataDir || "正在读取…")}</code></div>
            <button type="button" class="ghost-btn data-copy-path" id="dataCopyPathBtn" ${dataDir ? "" : "disabled"}>复制路径</button>
          </div>
        </div>
        <section class="data-section data-worldpack">
          <div class="data-section-head"><h3>世界包</h3><span class="data-kicker">推荐迁移</span></div>
          <p>把一个世界的世界书、绑定角色卡与群像设定打成一包；不含聊天记录。导入时自动换新名，不覆盖已有世界或角色。</p>
          <div class="data-worldpack-row">
            <label class="data-worldpack-select"><span>选择世界</span><select id="dataWorldPackSelect" ${worldOptions ? "" : "disabled"}>${worldOptions || '<option value="">还没有世界书</option>'}</select></label>
            <div class="data-worldpack-actions">
              <button type="button" class="ghost-btn data-primary" id="dataWorldPackExportBtn" ${worldOptions ? "" : "disabled"}>导出世界包</button>
              <button type="button" class="ghost-btn" id="dataWorldPackImportBtn">导入世界包</button>
            </div>
          </div>
          <input type="file" id="dataWorldPackFile" accept=".json,application/json" hidden>
          <div class="data-worldpack-foot">适合把一整套设定分享给朋友，或搬到另一台电脑；换机整库迁移仍可用下面的「备份与恢复」。</div>
        </section>
        <section class="data-section">
          <div class="data-section-head"><h3>备份与恢复</h3><span class="data-kicker">整库</span></div>
          <p>整库备份包含角色、聊天、记忆和世界书，不含旧备份；恢复会覆盖当前数据，但会先自动留一份安全备份。</p>
          <div class="chat-action-row">
            <button type="button" class="ghost-btn" id="dataBackupBtn">创建备份</button>
            <button type="button" class="ghost-btn" id="dataBackupListBtn">查看本地备份</button>
          </div>
        </section>
        <section class="data-section">
          <h3>单个文件导出与迁移</h3>
          <p>导出文件直接下载到浏览器下载目录；导入聊天默认不覆盖已有会话。只想带一个世界走，优先用上面的「世界包」。</p>
          <div class="chat-action-row">
            <button type="button" class="ghost-btn" id="dataExportChatBtn" ${hasChat ? "" : "disabled"}>导出当前会话 JSONL</button>
            <button type="button" class="ghost-btn" id="dataImportChatBtn" ${hasCharacter ? "" : "disabled"}>导入聊天到新会话</button>
          </div>
          <div class="chat-action-row">
            <button type="button" class="ghost-btn" id="dataExportPngBtn" ${hasCharacter ? "" : "disabled"}>导出角色 PNG</button>
            <button type="button" class="ghost-btn" id="dataExportJsonBtn" ${hasCharacter ? "" : "disabled"}>导出角色 JSON</button>
            <button type="button" class="ghost-btn" id="dataImportJsonBtn">导入角色 JSON</button>
          </div>
        </section>
        <section class="data-section">
          <h3>当前会话</h3>
          <div class="chat-action-row">
            <button type="button" class="ghost-btn" id="dataHideChatBtn" ${hasChat ? "" : "disabled"}>${state.chatSettings?.hidden ? "取消隐藏当前会话" : "隐藏当前会话"}</button>
          </div>
        </section>`,
    confirmText: "关闭",
    onOpen: () => {
      const pathEl = $("#dataDirPath");
      const copyPathBtn = $<HTMLButtonElement>("#dataCopyPathBtn");
      const bindPath = (dir: string) => {
        const value = dir.trim();
        if (pathEl) pathEl.textContent = value || "当前实例未返回数据目录";
        if (!copyPathBtn) return;
        copyPathBtn.disabled = !value;
        copyPathBtn.onclick = async () => {
          if (!value) return;
          try {
            await navigator.clipboard.writeText(value);
            toast("数据位置已复制");
          } catch {
            toast("复制失败，请手动选择路径", true);
          }
        };
      };
      if (dataDir) bindPath(dataDir);
      else {
        getJSON<{ data_dir?: string }>("api/server")
          .then((info) => bindPath(String(info?.data_dir || "")))
          .catch(() => bindPath(""));
      }

      const packSelect = $<HTMLSelectElement>("#dataWorldPackSelect");
      const packExportBtn = $<HTMLButtonElement>("#dataWorldPackExportBtn");
      const packImportBtn = $<HTMLButtonElement>("#dataWorldPackImportBtn");
      const packFile = $<HTMLInputElement>("#dataWorldPackFile");
      packExportBtn?.addEventListener("click", async () => {
        const worldName = packSelect?.value || "";
        if (!worldName) return;
        packExportBtn.disabled = true;
        packExportBtn.textContent = "正在打包…";
        try {
          await exportWorldPackage(worldName);
        } catch (err: unknown) {
          toast(`导出世界包失败：${errorMessage(err)}`, true);
        } finally {
          packExportBtn.disabled = false;
          packExportBtn.textContent = "导出世界包";
        }
      });
      packImportBtn?.addEventListener("click", () => packFile?.click());
      packFile?.addEventListener("change", async () => {
        const file = packFile.files?.[0];
        packFile.value = "";
        if (!file) return;
        if (packImportBtn) {
          packImportBtn.disabled = true;
          packImportBtn.textContent = "正在导入…";
        }
        try {
          const summary = await importWorldPackageFile(file);
          closeModal(true);
          const reused = summary.reusedCharacters ? ` · 复用 ${summary.reusedCharacters} 位已有角色` : "";
          const skipped = summary.skippedGroups ? ` · 跳过 ${summary.skippedGroups} 个群像` : "";
          toast(`世界包已导入为「${summary.worldName}」：${summary.entries} 条世界书 · 新增 ${summary.characters} 位角色${reused} · ${summary.groups} 个群像${skipped}`);
        } catch (err: unknown) {
          toast(`导入世界包失败：${errorMessage(err)}`, true);
          if (packImportBtn) {
            packImportBtn.disabled = false;
            packImportBtn.textContent = "导入世界包";
          }
        }
      });

      $("#dataBackupBtn").addEventListener("click", createBackupNow);
      $("#dataBackupListBtn").addEventListener("click", openBackupList);
      $("#dataExportChatBtn").addEventListener("click", () => {
        if (!hasChat) return;
        downloadFrom(`${chatPath()}/export`, `${state.character!.id}-${state.chatId}.jsonl`);
      });
      $("#dataImportChatBtn").addEventListener("click", importChatFile);
      $("#dataExportPngBtn").addEventListener("click", () => {
        if (!hasCharacter) return;
        downloadFrom(`api/characters/${encodeURIComponent(state.character!.id)}/export?format=png`, `${state.character!.id}.png`);
      });
      $("#dataExportJsonBtn").addEventListener("click", () => {
        if (!hasCharacter) return;
        downloadFrom(`api/characters/${encodeURIComponent(state.character!.id)}/export?format=json`, `${state.character!.id}.json`);
      });
      $("#dataImportJsonBtn").addEventListener("click", importCharacterJson);
      $("#dataHideChatBtn").addEventListener("click", () => toggleHiddenChat());
    },
    onConfirm: async () => closeModal(),
  });
}

export async function loadQuickReplies() {
  try {
    state.quickReplies = await getJSON("api/quick-replies");
  } catch {
    state.quickReplies = [];
  }
  renderQuickStrip();
}

export async function loadPersonas() {
  try {
    state.personas = await getJSON("api/personas");
  } catch {
    state.personas = [];
  }
  renderPersona();
  renderPreset();
}
