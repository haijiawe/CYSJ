// 后台角色详情「立绘」页签：主立绘、三视图、表情差分与其他参考图。
import { apiUrl, escapeHtml, getJSON, toast, withToken } from "./core.ts";
import { assetUrl } from "../shared.ts";
import { imageFileToPng } from "./kit.ts";
import { askConfirm } from "../dialog-overlay.ts";
import { EVENTS } from "../events.ts";
import type { CharacterAssetSummary } from "../app/types.ts";

const esc = escapeHtml;

const ASSET_KINDS: Array<{ key: string; label: string; hint: string }> = [
  { key: "portrait", label: "主立绘", hint: "全身立绘；新上传的一张会成为舞台右栏角色卡的当前展示图。" },
  { key: "turnaround", label: "三视图", hint: "正面 / 侧面 / 背面设定图；新上传的一张可在舞台右栏展开查看。" },
  { key: "expression", label: "表情差分", hint: "表情变化参考，可以上传多张。" },
  { key: "other", label: "其他参考", hint: "服装、道具、配色等补充参考图。" },
];

interface AssetHostState {
  characterId: string;
  assets: CharacterAssetSummary[];
  loading: boolean;
  uploading: string;
}

let activeState: AssetHostState | null = null;

function assetUrlFor(asset: CharacterAssetSummary): string {
  const url = assetUrl(asset.url);
  return `${url}${url.includes("?") ? "&" : "?"}v=${asset.updated_at_ms || Date.now()}`;
}

function byteLabel(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

function assetCardHtml(asset: CharacterAssetSummary): string {
  return `
    <div class="bsx-asset-card" data-asset-id="${esc(asset.id)}">
      <button class="bsx-asset-preview" type="button" data-asset-open="${esc(asset.id)}" title="点击放大查看">
        <img src="${esc(assetUrlFor(asset))}" alt="${esc(asset.label || asset.kind)}">
      </button>
      <div class="bsx-asset-meta">
        <b>${esc(asset.label || asset.kind)}</b>
        <small>${esc(byteLabel(asset.bytes))}</small>
      </div>
      <div class="bsx-asset-actions">
        <button class="bsx-btn danger" type="button" data-asset-delete="${esc(asset.id)}">删除</button>
      </div>
    </div>`;
}

function renderAssets(host: HTMLElement, state: AssetHostState) {
  if (state.loading) {
    host.innerHTML = '<div class="bsx-loading">读取立绘资产…</div>';
    return;
  }
  const sections = ASSET_KINDS.map((kind) => {
    const items = state.assets.filter((asset) => asset.kind === kind.key);
    const busy = state.uploading === kind.key;
    return `
      <section class="bsx-asset-section" data-asset-kind="${esc(kind.key)}">
        <div class="bsx-detail-head">
          <div>
            <h3>${esc(kind.label)}</h3>
            <span class="sub">${esc(kind.hint)}${items.length ? ` · 已有 ${items.length} 张` : ""}</span>
          </div>
          <div class="bsx-actions">
            <button class="bsx-btn primary" type="button" data-asset-upload="${esc(kind.key)}"${busy ? " disabled" : ""}>${busy ? "上传中…" : "上传图片"}</button>
          </div>
        </div>
        <div class="bsx-asset-grid">
          ${items.length
            ? items.map(assetCardHtml).join("")
            : `<div class="bsx-asset-empty">还没有${esc(kind.label)}。点右上角上传 PNG/JPG/WebP，浏览器会转成 PNG 保存。</div>`}
        </div>
        <input type="file" accept="image/png,image/jpeg,image/webp" data-asset-input="${esc(kind.key)}" hidden>
      </section>`;
  }).join("");
  host.innerHTML = `
    <p class="bsx-note" style="margin-bottom:12px">立绘资产独立于角色主头像保存，不会改角色卡文件；上传后在舞台右栏角色卡优先展示主立绘，三视图和表情差分可在后台随时查看。</p>
    ${sections}`;
}

async function loadAssets(host: HTMLElement, state: AssetHostState) {
  state.loading = true;
  renderAssets(host, state);
  try {
    const data = await getJSON<{ assets?: CharacterAssetSummary[] }>(
      `api/characters/${encodeURIComponent(state.characterId)}/assets`,
    );
    state.assets = Array.isArray(data.assets) ? data.assets : [];
    state.loading = false;
    renderAssets(host, state);
  } catch (err) {
    state.loading = false;
    host.innerHTML = `<div class="bsx-detail">${esc(String(err instanceof Error ? err.message : err))}</div>`;
    toast("立绘资产读取失败", true);
  }
}

async function uploadAsset(host: HTMLElement, state: AssetHostState, kind: string, file: File) {
  if (!state.characterId) return;
  state.uploading = kind;
  renderAssets(host, state);
  try {
    toast("正在处理立绘…");
    const blob = await imageFileToPng(file, 2048);
    const label = file.name.replace(/\.[^.]+$/, "").trim() || ASSET_KINDS.find((item) => item.key === kind)?.label || "";
    const query = new URLSearchParams({ kind, label });
    const response = await fetch(
      apiUrl(`api/characters/${encodeURIComponent(state.characterId)}/assets?${query.toString()}`),
      withToken({
        method: "POST",
        headers: { "content-type": "image/png" },
        body: blob,
      }),
    );
    if (!response.ok) {
      const body = (await response.json().catch(() => ({}))) as { error?: string };
      throw new Error(body.error || `上传失败（${response.status}）`);
    }
    state.uploading = "";
    await loadAssets(host, state);
    window.dispatchEvent(new CustomEvent(EVENTS.characterAssetsChanged, { detail: { id: state.characterId } }));
    toast("立绘已上传");
  } catch (err) {
    state.uploading = "";
    renderAssets(host, state);
    toast(`立绘上传失败：${err instanceof Error ? err.message : String(err)}`, true);
  }
}

async function deleteAsset(host: HTMLElement, state: AssetHostState, assetId: string) {
  const asset = state.assets.find((item) => item.id === assetId);
  const name = asset?.label || "这张立绘";
  if (!(await askConfirm(`删除「${name}」？`, { title: "删除立绘", confirmLabel: "删除" }))) return;
  try {
    const response = await fetch(
      apiUrl(`api/characters/${encodeURIComponent(state.characterId)}/assets/${encodeURIComponent(assetId)}`),
      withToken({ method: "DELETE" }),
    );
    if (!response.ok) {
      const body = (await response.json().catch(() => ({}))) as { error?: string };
      throw new Error(body.error || `删除失败（${response.status}）`);
    }
    state.assets = state.assets.filter((item) => item.id !== assetId);
    renderAssets(host, state);
    window.dispatchEvent(new CustomEvent(EVENTS.characterAssetsChanged, { detail: { id: state.characterId } }));
    toast("立绘已删除");
  } catch (err) {
    toast(`删除立绘失败：${err instanceof Error ? err.message : String(err)}`, true);
  }
}

function showLightbox(host: HTMLElement, asset: CharacterAssetSummary) {
  host.querySelector(".bsx-asset-lightbox")?.remove();
  const box = document.createElement("div");
  box.className = "bsx-asset-lightbox";
  box.innerHTML = `
    <button class="bsx-asset-lightbox-close" type="button" aria-label="关闭预览">×</button>
    <img src="${esc(assetUrlFor(asset))}" alt="${esc(asset.label || asset.kind)}">
    <span>${esc(asset.label || asset.kind)}</span>`;
  box.addEventListener("click", (event) => {
    const target = event.target as HTMLElement;
    if (target.closest(".bsx-asset-lightbox-close") || target === box) box.remove();
  });
  host.append(box);
}

export async function mountCharacterAssets(
  host: HTMLElement,
  options: { characterId: string; characterName?: string },
): Promise<void> {
  const state: AssetHostState = {
    characterId: options.characterId,
    assets: [],
    loading: true,
    uploading: "",
  };
  activeState = state;
  if (!host.dataset.assetsBound) {
    host.dataset.assetsBound = "1";
    host.addEventListener("click", (event: MouseEvent) => {
      const target = event.target as HTMLElement;
      const upload = target.closest<HTMLElement>("[data-asset-upload]");
      if (upload && host.contains(upload)) {
        host.querySelector<HTMLInputElement>(`[data-asset-input="${upload.dataset.assetUpload || ""}"]`)?.click();
        return;
      }
      const del = target.closest<HTMLElement>("[data-asset-delete]");
      if (del && host.contains(del) && activeState) {
        void deleteAsset(host, activeState, del.dataset.assetDelete || "");
        return;
      }
      const open = target.closest<HTMLElement>("[data-asset-open]");
      if (open && host.contains(open) && activeState) {
        const asset = activeState.assets.find((item) => item.id === open.dataset.assetOpen);
        if (asset) showLightbox(host, asset);
      }
    });
    host.addEventListener("change", (event: Event) => {
      const input = event.target as HTMLElement;
      if (!(input instanceof HTMLInputElement)) return;
      const kind = input.dataset.assetInput;
      if (!kind) return;
      const file = input.files?.[0];
      input.value = "";
      if (file && activeState) void uploadAsset(host, activeState, kind, file);
    });
  }
  await loadAssets(host, state);
}