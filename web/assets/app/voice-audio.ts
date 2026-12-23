// 工作台语音 · 音频编码、转写上传与错误解析。
import { apiUrl, askToken, clearToken, withToken } from "./api.ts";

export function floatToPcm16k(input: Float32Array, sampleRate: number) {
  const rate = 16_000;
  const length = Math.max(1, Math.floor((input.length * rate) / sampleRate));
  const buffer = new ArrayBuffer(length * 2);
  const view = new DataView(buffer);
  for (let i = 0; i < length; i += 1) {
    const index = Math.min(input.length - 1, Math.floor((i * sampleRate) / rate));
    const value = Math.max(-1, Math.min(1, input[index]));
    view.setInt16(i * 2, value < 0 ? value * 0x8000 : value * 0x7fff, true);
  }
  return new Uint8Array(buffer);
}

export async function toSpeechWav(context: AudioContext | null, blob: Blob) {
  if (!context) throw new Error("音频上下文已关闭");
  const decoded = await context.decodeAudioData(await blob.arrayBuffer());
  const rate = 16_000;
  const frames = Math.max(1, Math.ceil(decoded.duration * rate));
  const OfflineContext = window.OfflineAudioContext || window.webkitOfflineAudioContext;
  if (!OfflineContext) throw new Error("当前浏览器不支持音频重采样");
  const offline = new OfflineContext(1, frames, rate);
  const source = offline.createBufferSource();
  source.buffer = decoded;
  source.connect(offline.destination);
  source.start();
  const rendered = await offline.startRendering();
  const samples = rendered.getChannelData(0);
  const buffer = new ArrayBuffer(44 + samples.length * 2);
  const view = new DataView(buffer);
  const write = (offset: number, text: string) => {
    for (let i = 0; i < text.length; i += 1) {
      view.setUint8(offset + i, text.charCodeAt(i));
    }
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

export async function readError(response: Response) {
  try {
    const data = await response.json();
    return data?.error || data?.message || `HTTP ${response.status}`;
  } catch {
    return `HTTP ${response.status}`;
  }
}

export async function uploadAudio(blob: Blob) {
  const language = (navigator.language || "").toLowerCase().startsWith("zh") ? "Chinese" : "Auto";
  const request = () => fetch(
    apiUrl(`api/asr?language=${encodeURIComponent(language)}`),
    withToken({
      method: "POST",
      headers: { "content-type": blob.type || "audio/webm" },
      body: blob,
    }),
  );
  let response = await request();
  if (response.status === 401) {
    clearToken();
    if (await askToken()) response = await request();
  }
  if (!response.ok) throw new Error(await readError(response));
  return response.json();
}