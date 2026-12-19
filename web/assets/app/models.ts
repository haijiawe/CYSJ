// 工作台 · 模型目录与能力
import { errorMessage, getJSON } from "./api.ts";
import { state } from "./state.ts";

export interface ModelCatalogEntry {
  id: string;
  display_name?: string | null;
  owned_by?: string | null;
  context_length?: number | null;
  context_window?: number | null;
  max_input_tokens?: number | null;
  max_output_tokens?: number | null;
  created?: number | null;
  created_at?: string | null;
  object?: string | null;
  type?: string | null;
  magpie_label?: string | null;
  reasoning?: boolean;
  reasoning_levels?: string[];
  tool_call?: boolean;
  supported_parameters?: string[];
  input_modalities?: string[];
  output_modalities?: string[];
  native_endpoints?: string[];
  pricing?: Record<string, string>;
}

const FALLBACK_LEVELS = ["none", "low", "medium", "high", "max"];

export async function loadModelCatalog(): Promise<void> {
  state.modelCatalogState = "loading";
  state.modelCatalogError = "";
  try {
    const data = await getJSON("api/models");
    state.modelCatalog = Array.isArray(data.models) ? data.models : [];
    state.modelCatalogDefault = data.default_reasoning_effort || "";
    state.modelCatalogCurrent = data.current || "";
    if (state.modelCatalog.length) {
      state.modelCatalogState = "ready";
    } else {
      state.modelCatalogState = "error";
      state.modelCatalogError = "网关没有返回可用模型";
    }
  } catch (err: unknown) {
    // 网关目录只是设置辅助；失败不能挡住角色和聊天。
    state.modelCatalog = [];
    state.modelCatalogDefault = "";
    state.modelCatalogCurrent = "";
    state.modelCatalogState = "error";
    state.modelCatalogError = errorMessage(err) || "模型目录不可用";
    console.warn("模型目录读取失败", err);
  }
}

export function modelEntry(id: string): ModelCatalogEntry | null {
  const key = String(id || "").trim();
  if (!key) return null;
  return (state.modelCatalog || []).find((entry: ModelCatalogEntry) => entry.id === key) || null;
}

export function modelIds(): string[] {
  return (state.modelCatalog || []).map((entry: ModelCatalogEntry) => entry.id).filter(Boolean);
}

export function reasoningLevelsFor(id: string): string[] {
  const entry = modelEntry(id);
  if (entry && entry.reasoning === false) return ["none"];
  const levels = entry?.reasoning_levels || [];
  const clean = levels.map((level) => String(level).trim()).filter(Boolean);
  return clean.length ? clean : FALLBACK_LEVELS.slice();
}

export function defaultReasoningEffort(): string {
  return state.modelCatalogDefault || "";
}

export function modelHint(id: string): string {
  const key = String(id || "").trim();
  const entry = modelEntry(key);
  if (!entry) {
    return key
      ? `目录未声明 ${key} 的能力；仍按网关实际支持生效。`
      : "留空使用全局演员模型。";
  }
  const name = entry.display_name ? `${entry.display_name}（${entry.id}）` : entry.id;
  const context = formatTokenCount(entry.context_length);
  const input = formatTokenCount(entry.max_input_tokens);
  const output = formatTokenCount(entry.max_output_tokens);
  const levels = entry.reasoning === false ? ["不支持"] : reasoningLevelsFor(key);
  const capabilities = capabilityLabels(entry);
  const detail = [
    `上下文 ${context}`,
    `最大输入 ${input}`,
    `最大输出 ${output}`,
    `思路 ${levels.join(" / ")}`,
    `能力 ${capabilities.join(" / ") || "未声明"}`,
  ];
  return `${name} · ${detail.join(" · ")}`;
}

export function modelDetail(id: string): string {
  const key = String(id || "").trim();
  const entry = modelEntry(key);
  if (!entry) return "";
  const details: string[] = [];
  if (entry.context_window && entry.context_window !== entry.context_length) {
    details.push(`窗口 ${formatTokenCount(entry.context_window)}`);
  }
  if (entry.native_endpoints?.length) {
    details.push(`端点 ${entry.native_endpoints.join(" / ")}`);
  }
  const prices = pricingLabels(entry.pricing);
  if (prices.length) details.push(`价格 ${prices.join(" · ")}`);
  if (entry.created_at) details.push(`发布 ${String(entry.created_at).slice(0, 10)}`);
  if (entry.magpie_label) details.push(`网关标签 ${entry.magpie_label}`);
  if (entry.type || entry.object) details.push(`档案 ${[entry.type, entry.object].filter(Boolean).join(" / ")}`);
  return details.join(" · ");
}

function capabilityLabels(entry: ModelCatalogEntry): string[] {
  const labels: string[] = [];
  const parameters = entry.supported_parameters || [];
  if (entry.tool_call || parameters.includes("tools") || parameters.includes("tool_choice")) {
    labels.push("工具调用");
  }
  const input = entry.input_modalities || [];
  if (input.includes("image")) labels.push("图片输入");
  if (input.includes("audio")) labels.push("音频输入");
  if (input.includes("video")) labels.push("视频输入");
  const output = entry.output_modalities || [];
  if (output.includes("image")) labels.push("图片输出");
  if (output.includes("audio")) labels.push("音频输出");
  return labels;
}

function pricingLabels(pricing?: Record<string, string>): string[] {
  if (!pricing) return [];
  const labels: string[] = [];
  const input = pricePerMillion(pricing.prompt);
  const output = pricePerMillion(pricing.completion);
  const cache = pricePerMillion(pricing.input_cache_read);
  if (input) labels.push(`${input} 输入`);
  if (output) labels.push(`${output} 输出`);
  if (cache) labels.push(`${cache} 缓存读`);
  return labels;
}

function pricePerMillion(value?: string): string {
  if (value === undefined || value === null || value === "") return "";
  const number = Number(value);
  if (!Number.isFinite(number)) return String(value);
  if (number === 0) return "免费";
  const perMillion = number * 1_000_000;
  return `$${perMillion >= 1 ? perMillion.toFixed(2) : perMillion.toFixed(3)}/M`;
}

function formatTokenCount(value?: number | null): string {
  if (!value || value <= 0) return "—";
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(value % 1_000_000 === 0 ? 0 : 1)}M`;
  if (value >= 1_000) return `${Math.round(value / 1_000)}k`;
  return String(value);
}
