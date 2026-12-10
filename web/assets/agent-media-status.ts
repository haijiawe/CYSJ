// 在 Agent 设置里显示真实图像/语音后端状态。
// 只读 /api/settings，不改配置；拿不到状态时明确说“未知”，不猜厂商或能力。
import { errorMessage, getJSON } from "./shared.ts";

interface MediaServices {
  image?: boolean;
  image_local?: boolean;
  image_cloud?: boolean;
  image_model?: string;
  tts?: boolean;
  asr?: boolean;
  streaming_asr?: boolean;
}

const windows = /Windows/i.test(navigator.userAgent || "");

function imageText(services: MediaServices | undefined) {
  if (!services?.image) return "当前实例没有可用的图像服务；Agent 的 image.generate / image.edit 会返回 503。";
  const parts: string[] = [];
  parts.push(services.image_local ? "本地图像已配置" : "本地图像未配置（不会伪装成本地出图）");
  parts.push(services.image_cloud ? "云端图像已配置" : "云端图像未配置");
  if (services.image_model) parts.push(`服务端别名：${services.image_model}`);
  parts.push("别名不能证明厂商或底座；厂商元数据以服务端实际返回为准");
  return `图像后端：${parts.join("；")}。`;
}

function voiceText(services: MediaServices | undefined) {
  if (!services?.tts && !services?.asr) {
    return "当前实例没有配置 TTS/ASR；语音按钮会提示不可用。";
  }
  const parts = [
    services.tts ? "TTS 可用" : "TTS 不可用",
    services.asr ? `ASR 可用${services.streaming_asr ? "（含流式）" : "（整段）"}` : "ASR 不可用",
  ];
  if (windows && services.tts) {
    parts.push("Windows 离线后端使用 SAPI，中文识别和音色质量有限");
  }
  parts.push("蓝牙耳机需先在系统设置里配对；移动端局域网访问还需要浏览器允许麦克风");
  return `语音服务：${parts.join("；")}。`;
}

async function refresh() {
  const imageEl = document.getElementById("imageBackendStatus");
  const voiceEl = document.getElementById("voiceEngineStatus");
  try {
    const settings = await getJSON<{ services?: MediaServices }>("api/settings");
    if (imageEl) imageEl.textContent = imageText(settings.services);
    if (voiceEl) voiceEl.textContent = voiceText(settings.services);
  } catch (err: unknown) {
    const message = `读取媒体状态失败：${errorMessage(err)}`;
    if (imageEl) imageEl.textContent = message;
    if (voiceEl) voiceEl.textContent = message;
  }
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", () => void refresh(), { once: true });
} else {
  void refresh();
}
