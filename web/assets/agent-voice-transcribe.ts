// Agent 语音 · 转写音频重采样与文件上传识别。
import { apiUrl, askToken, clearToken, errorMessage, toast, withToken } from "./shared.ts";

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
export async function handleRecordedBlob(blob: Blob, deps: {
  isActive: () => boolean;
  getAudioContext: () => AudioContext | null;
  finishStreaming: () => Promise<string | null>;
  submitTranscript: (text: string) => Promise<void>;
  setPhase: (phase: string, text: string) => void;
}) {
  if (!deps.isActive()) return;
  try {
    const streamed = await deps.finishStreaming();
    if (!deps.isActive()) return;
    if (streamed) {
      await deps.submitTranscript(streamed);
      return;
    }
    if (!blob || blob.size < 1_200) {
      deps.setPhase("listening", "继续说吧…");
      return;
    }
    const wav = await toSpeechWav(deps.getAudioContext(), blob);
    const result = await transcribeFile(wav);
    if (!deps.isActive()) return;
    const text = String(result?.text || "").trim();
    if (text) await deps.submitTranscript(text);
    else deps.setPhase("listening", "没听清，再说一次");
  } catch (err: unknown) {
    if (deps.isActive()) {
      toast(errorMessage(err) || "语音识别失败", true);
      deps.setPhase("listening", "继续说吧…");
    }
  }
}