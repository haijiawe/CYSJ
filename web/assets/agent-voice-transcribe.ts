// Agent 语音 · 转写音频重采样与文件上传识别。
import { apiUrl, askToken, clearToken, withToken } from "./shared.ts";

export async function toSpeechWav(context: AudioContext | null, blob: Blob) {
  if (!context) throw new Error("音频上下文已关闭");
  const decoded = await context.decodeAudioData(await blob.arrayBuffer());
  const rate = 16_000;
  const length = Math.max(1, Math.ceil(decoded.duration * rate));
  const Offline = window.OfflineAudioContext || window.webkitOfflineAudioContext;
  if (!Offline) throw new Error("当前浏览器不支持音频重采样");
  const offline = new Offline(1, length, rate);
  const source = offline.createBufferSource();
  source.buffer = decoded;
  source.connect(offline.destination);
  source.start();
  const rendered = await offline.startRendering();
  const samples = rendered.getChannelData(0);
  const buffer = new ArrayBuffer(44 + samples.length * 2);
  const view = new DataView(buffer);
  const write = (offset: number, text: string) => {
    for (let i = 0; i < text.length; i += 1) view.setUint8(offset + i, text.charCodeAt(i));
  };
  write(0, "RIFF");
  view.setUint32(4, 36 + samples.length * 2, true);
  write(8, "WAVE");
  write(12, "fmt ");
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  write(36, "data");
  view.setUint32(40, samples.length * 2, true);
  let offset = 44;
  for (let i = 0; i < samples.length; i += 1) {
    const value = Math.max(-1, Math.min(1, samples[i]));
    view.setInt16(offset, value < 0 ? value * 0x8000 : value * 0x7fff, true);
    offset += 2;
  }
  return new Blob([buffer], { type: "audio/wav" });
}

export async function transcribeFile(blob: Blob) {
  const language = (navigator.language || "").toLowerCase().startsWith("zh") ? "Chinese" : "Auto";
  const send = () =>
    fetch(apiUrl(`api/asr?language=${encodeURIComponent(language)}`), withToken({
      method: "POST",
      headers: { "content-type": blob.type || "audio/wav" },
      body: blob,
    }));
  let response = await send();
  if (response.status === 401) {
    clearToken();
    if (await askToken()) response = await send();
  }
  if (!response.ok) {
    let message = `HTTP ${response.status}`;
    try {
      const payload = await response.json();
      message = payload.error || payload.message || message;
    } catch (_: unknown) {}
    throw new Error(message);
  }
  return response.json();
}