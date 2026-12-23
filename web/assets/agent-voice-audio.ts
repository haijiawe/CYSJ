// Agent 语音 · 音频基础工具：RMS、PCM16K 重采样、录音 MIME 与 TTS 文本清洗。

export const TTS_MAX_CHARS = 1_400;
export function readRms(analyser: AnalyserNode | null) {
  if (!analyser) return 0;
  const samples = new Uint8Array(analyser.fftSize);
  analyser.getByteTimeDomainData(samples);
  let sum = 0;
  for (let i = 0; i < samples.length; i += 1) {
    const value = (samples[i] - 128) / 128;
    sum += value * value;
  }
  return Math.sqrt(sum / samples.length);
}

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


export function pickRecorderMime() {
  const candidates = ["audio/webm;codecs=opus", "audio/webm", "audio/ogg;codecs=opus"];
  return candidates.find((mime) => window.MediaRecorder?.isTypeSupported?.(mime)) || "";
}


export function speakable(text: string, maxChars = 1_400) {
  let value = String(text || "");
  value = value.replace(/```[\s\S]*?```/g, " 代码块 ");
  value = value.replace(/`([^`]+)`/g, "$1");
  value = value.replace(/!\[[^\]]*\]\([^)]*\)/g, " ");
  value = value.replace(/\[([^\]]+)\]\([^)]*\)/g, "$1");
  value = value.replace(/https?:\/\/\S+/g, " 链接 ");
  value = value.replace(/[#>*_~|]+/g, " ");
  value = value.replace(/\s+/g, " ").trim();
  if (value.length > maxChars) value = `${value.slice(0, maxChars)}…`;
  return value;
}

