// 后台共享小工具：面板样式、请求、表单字段、JSON 读写、图片转 PNG。
import { apiUrl, escapeHtml, withToken } from "./core.ts";
import { BACKSTAGE_CSS } from "./backstage-css.ts";
export const CSS = BACKSTAGE_CSS;

import { assetUrl, downloadFile, errorMessage, firstChar } from "../shared.ts";

export { firstChar };

const esc = escapeHtml;

export function ensureStyles() {
  if (document.getElementById("backstageRuntimeStyle")) return;
  const style = document.createElement("style");
  style.id = "backstageRuntimeStyle";
  style.textContent = CSS;
  document.head.append(style);
}

export async function send(method: string, path: string, body?: unknown) {
  const headers: Record<string, string> = {};
  const options: RequestInit = { method, headers };
  if (body !== undefined) {
    headers["content-type"] = "application/json";
    options.body = JSON.stringify(body);
  }
  const res = await fetch(apiUrl(path), withToken(options));
  if (!res.ok) {
    let message = `${res.status} ${res.statusText}`;
    try {
      const data = (await res.json()) as { error?: string };
      message = data.error || message;
    } catch {
      /* 响应不是 JSON 时沿用状态码文案 */
    }
    throw new Error(message);
  }
  if (res.status === 204) return null;
  return res.json();
}

export interface ShellView {
  kicker: string;
  title: string;
  count: string | number;
  rows: string;
  detail: string;
}

export function shell({ kicker, title, count, rows, detail }: ShellView) {
  return `
    <div class="bsx">
      <aside class="bsx-list">
        <div class="bsx-head">
          <div><div class="eyebrow">${esc(kicker)}</div><h2>${esc(title)}</h2></div>
          <div class="bsx-count">${esc(count)}</div>
        </div>
        <div class="bsx-rows">${rows}</div>
      </aside>
      <section class="bsx-detail">${detail}</section>
    </div>`;
}

export interface FieldOptions {
  textarea?: boolean;
  rows?: number;
  type?: string;
  placeholder?: string;
}

export function field(label: string, name: string, value: unknown, { textarea = false, rows = 3, type = "text", placeholder = "" }: FieldOptions = {}) {
  const v = esc(value ?? "");
  const id = `bsx-${name}`;
  if (textarea) {
    return `<div class="bsx-field"><label for="${id}">${esc(label)}</label><textarea id="${id}" name="${esc(name)}" rows="${rows}">${v}</textarea></div>`;
  }
  return `<div class="bsx-field"><label for="${id}">${esc(label)}</label><input id="${id}" name="${esc(name)}" type="${esc(type)}" value="${v}" placeholder="${esc(placeholder)}" autocomplete="off" /></div>`;
}

export function formatStamp(value: unknown) {
  const ms = Number(value);
  if (!Number.isFinite(ms) || ms <= 0) return "—";
  return new Date(ms).toLocaleString("zh-CN", { hour12: false });
}

/// 用户点按钮时选择一个 JSON 文件；取消返回 null。调用必须发生在
/// 点击手势里，否则浏览器会拦掉 file picker。
export function pickJsonFile(): Promise<File | null> {
  return new Promise<File | null>((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = "application/json,.json";
    input.hidden = true;
    input.addEventListener("change", () => {
      const file = input.files?.[0] || null;
      input.remove();
      resolve(file);
    });
    input.addEventListener("cancel", () => {
      input.remove();
      resolve(null);
    });
    document.body.appendChild(input);
    input.click();
  });
}

export async function readJsonFile(file: File): Promise<unknown> {
  const text = await file.text();
  try {
    return JSON.parse(text) as unknown;
  } catch (err) {
    throw new Error(`JSON 解析失败：${errorMessage(err)}`);
  }
}

export function safeFilename(name: unknown, fallback: unknown) {
  const base = String(name || "")
    .trim()
    .replace(/[\\/:*?"<>|]+/g, "-")
    .slice(0, 80);
  return `${base || fallback}.json`;
}

export function textValue(root: ParentNode, selector: string): string {
  const control = root.querySelector(selector);
  return control instanceof HTMLInputElement
    || control instanceof HTMLTextAreaElement
    || control instanceof HTMLSelectElement
    ? control.value
    : "";
}

export function empty(text: unknown, hint = "") {
  return `<div class="bsx-empty"><b>${esc(text)}</b>${hint ? `<span>${esc(hint)}</span>` : ""}</div>`;
}

export function loadingSkeleton(label: string) {
  return `<div class="bsx-skeleton" role="status" aria-live="polite">
    <div class="bsx-skeleton-label">${esc(label)}</div>
    <span class="bsx-skeleton-line"></span>
    <span class="bsx-skeleton-line short"></span>
    <span class="bsx-skeleton-line"></span>
  </div>`;
}

export function errorBox(err: unknown) {
  return `<div class="bsx-error">读取失败：${esc(errorMessage(err))}</div>`;
}

export function characterAvatarUrl(id: string) {
  const base = assetUrl(`api/characters/${encodeURIComponent(id)}/avatar`);
  return `${base}${base.includes("?") ? "&" : "?"}v=${Date.now()}`;
}

export function linesOf(value: unknown): string[] {
  return String(value || "").split(/\r?\n/).map((line) => line.trim()).filter(Boolean);
}

export function jsonOf(value: unknown, fallback: unknown): unknown {
  const raw = String(value || "").trim();
  if (!raw) return fallback;
  try {
    return JSON.parse(raw) as unknown;
  } catch (err) {
    throw new Error(`JSON 格式错误：${errorMessage(err)}`);
  }
}

export const TTS_VOICES = ["alloy", "echo", "fable", "onyx", "nova", "shimmer"];

export function voiceOptions(selected: string) {
  const voices = selected && !TTS_VOICES.includes(selected)
    ? [selected, ...TTS_VOICES]
    : TTS_VOICES;
  return [`<option value="">跟随全局</option>`]
    .concat(voices.map((voice) => `<option value="${voice}"${voice === selected ? " selected" : ""}>${voice}</option>`))
    .join("");
}

export async function imageFileToPng(file: File, maxSize = 1024): Promise<Blob> {
  if (!file || !/^image\//.test(file.type)) throw new Error("请选择图片文件");
  const url = URL.createObjectURL(file);
  try {
    const image = await new Promise<HTMLImageElement>((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = () => reject(new Error("图片读取失败"));
      img.src = url;
    });
    const scale = Math.min(1, maxSize / Math.max(image.naturalWidth, image.naturalHeight));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(image.naturalWidth * scale));
    canvas.height = Math.max(1, Math.round(image.naturalHeight * scale));
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("浏览器无法处理图片");
    ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
    const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
    if (!blob) throw new Error("图片转 PNG 失败");
    return blob;
  } finally {
    URL.revokeObjectURL(url);
  }
}