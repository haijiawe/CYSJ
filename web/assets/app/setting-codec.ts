// 工作台 · 设置表单的纯值编解码（无 DOM / state 依赖，设置与预设可共用）。
export function numberOrNull(value: unknown): number | null {
  const trimmed = String(value ?? "").trim();
  if (!trimmed) return null;
  const number = Number(trimmed);
  return Number.isFinite(number) ? number : null;
}

export function parseLogitBias(value: unknown): Record<string, number> | null {
  const trimmed = String(value ?? "").trim();
  if (!trimmed) return null;
  const parsed = JSON.parse(trimmed);
  if (!parsed || Array.isArray(parsed) || typeof parsed !== "object") {
    throw new Error("logit_bias 必须是 JSON 对象");
  }
  const result: Record<string, number> = {};
  for (const [token, raw] of Object.entries(parsed)) {
    const number = Number(raw);
    if (!Number.isFinite(number) || number < -100 || number > 100) {
      throw new Error(`logit_bias 的 ${token} 必须是 -100..100 的数字`);
    }
    result[token] = number;
  }
  return result;
}

export function formatLogitBias(value: unknown) {
  return value && Object.keys(value).length ? JSON.stringify(value) : "";
}

export function templateToInput(value: unknown) {
  return String(value ?? "").replace(/\n/g, "\\n").replace(/\t/g, "\\t");
}

export function templateFromInput(value: unknown) {
  return String(value ?? "").replace(/\\n/g, "\n").replace(/\\t/g, "\t");
}