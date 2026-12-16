// 工作台 · 免提语音对话：麦克风 + 能量 VAD + 文件级 ASR + 自动 TTS
//
// 浏览器端不做流式识别：一段话说完后上传整段 webm，由后端调用本地/远端
// 转写服务。播放回复时仍然监听麦克风，检测到用户开口会立刻暂停 TTS，
// 形成可打断的免提对话。所有麦克风访问都必须由用户点击按钮触发。
import { errorMessage, apiUrl, askToken, clearToken, readToken, setStatus, toast, withToken } from "./api.ts";
import { $ } from "./dom.ts";
import { state } from "./state.ts";
import { send } from "./generate.ts";
import { sendSceneMessage } from "./scenes.ts";
import { lastAssistantMessage, speakMessage, stopSpeaking } from "./services.ts";

const SILENCE_MS = 900;
const MIN_VOICED_MS = 320;
const MAX_RECORD_MS = 30_000;
const SPEECH_THRESHOLD = 0.034;
const BARGE_IN_THRESHOLD = 0.085;
const FRAME_MS = 50;

interface VoiceSession {
  ws: WebSocket;
  open: boolean;
  queue: Uint8Array[];
  finalText: string;
  finishRequested: boolean;
  done: boolean;
  heard: boolean;
  resolveDone: ((text: string | null) => void) | null;
}

let active = false;
let busy = false;
let stream: MediaStream | null = null;
let audioContext: AudioContext | null = null;
let analyser: AnalyserNode | null = null;
let meterTimer = 0;
let recorder: MediaRecorder | null = null;
let chunks: BlobPart[] = [];
let processor: ScriptProcessorNode | null = null;
let silentGain: GainNode | null = null;
let streaming: VoiceSession | null = null;
let recordingStarted = 0;
let lastVoiceAt = 0;
let voicedMs = 0;
let ignoreUntil = 0;
let bargeFrames = 0;
let currentAudio: HTMLAudioElement | null = null;

function button() {
  return $("#voiceBtn");
}

function setButtonState(label: string, listening = false) {
  const el = button();
  if (!el) return;
  el.textContent = label;
  el.classList.toggle("listening", listening);
  el.setAttribute("aria-pressed", listening ? "true" : "false");
}

function messageCount() {
  const messages = state.sceneMode === "group"
    ? state.groupChat?.messages || []
    : state.chat?.messages || [];
  return messages.length;
}

function stopRecorder() {
  if (recorder && recorder.state !== "inactive") {
    try {
      recorder.stop();
    } catch {
      recorder = null;
      chunks = [];
    }
  }
}

function floatToPcm16k(input: Float32Array, sampleRate: number) {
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

function beginStreaming() {
  if (streaming || !active || !window.WebSocket) return;
  const language = (navigator.language || "").toLowerCase().startsWith("zh") ? "Chinese" : "Auto";
  let ws;
  try {
    const baseUrl = apiUrl(`api/asr/stream?language=${encodeURIComponent(language)}`)
      .replace(/^http:/, "ws:")
      .replace(/^https:/, "wss:");
    const token = readToken();
    const url = token
      ? `${baseUrl}${baseUrl.includes("?") ? "&" : "?"}token=${encodeURIComponent(token)}`
      : baseUrl;
    ws = new WebSocket(url);
  } catch {
    return;
  }
  const session: VoiceSession = {
    ws,
    open: false,
    queue: [],
    finalText: "",
    finishRequested: false,
    done: false,
    heard: false,
    resolveDone: null,
  };
  streaming = session;
  ws.binaryType = "arraybuffer";
  ws.onopen = () => {
    session.open = true;
    for (const chunk of session.queue) ws.send(chunk);
    session.queue = [];
    if (session.finishRequested) ws.send("end");
  };
  ws.onmessage = (event: MessageEvent) => {
    let data;
    try {
      data = JSON.parse(String(event.data));
    } catch {
      return;
    }
    if (data.type === "partial" && !busy) {
      session.heard = true;
      const input = $("#composerInput");
      if (input && data.text) input.value = data.text;
      setStatus("正在识别…");
    } else if (data.type === "final" && data.text) {
      session.heard = true;
      session.finalText = String(data.text).trim();
    } else if (data.type === "done") {
      session.done = true;
      session.resolveDone?.(session.finalText || null);
    }
  };
  ws.onerror = () => {
    if (!session.done) {
      session.done = true;
      session.resolveDone?.(session.finalText || null);
    }
  };
  ws.onclose = () => {
    if (!session.done) {
      session.done = true;
      session.resolveDone?.(session.finalText || null);
    }
  };
}

function finishStreaming() {
  const session = streaming;
  streaming = null;
  if (!session) return Promise.resolve(null);
  return new Promise((resolve: (text: string | null) => void) => {
    let settled = false;
    const finish = (text: string | null) => {
      if (settled) return;
      settled = true;
      try {
        session.ws.close();
      } catch {}
      resolve(String(text || "").trim() || null);
    };
    session.resolveDone = finish;
    if (session.open) {
      session.finishRequested = true;
      try {
        session.ws.send("end");
      } catch {
        finish(session.finalText);
      }
    } else {
      session.finishRequested = true;
    }
    window.setTimeout(() => finish(session.finalText), 12_000);
  });
}

function stopStreaming() {
  const session = streaming;
  streaming = null;
  if (session) {
    try {
      session.ws.close();
    } catch {}
  }
}

function startRecorder() {
  if (!stream || recorder || busy || !active) return;
  const preferred = ["audio/webm;codecs=opus", "audio/webm", "audio/ogg;codecs=opus"];
  const mimeType = preferred.find((type) => window.MediaRecorder?.isTypeSupported?.(type)) || "";
  try {
    recorder = mimeType ? new MediaRecorder(stream, { mimeType }) : new MediaRecorder(stream);
  } catch (err: unknown) {
    toast(`无法启动录音：${errorMessage(err)}`, true);
    return;
  }
  chunks = [];
  recordingStarted = performance.now();
  lastVoiceAt = recordingStarted;
  voicedMs = 0;
  beginStreaming();
  recorder.ondataavailable = (event: BlobEvent) => {
    if (event.data?.size) chunks.push(event.data);
  };
  recorder.onstop = () => {
    const type = recorder?.mimeType || mimeType || "audio/webm";
    const measured = voicedMs;
    const heard = Boolean(streaming?.heard);
    recorder = null;
    const blob = new Blob(chunks, { type });
    chunks = [];
    if (!heard && (measured < MIN_VOICED_MS || blob.size < 1200)) {
      stopStreaming();
      return;
    }
    void (async () => {
      try {
        const streamed = await finishStreaming();
        if (streamed) {
          await runTranscript(streamed);
          return;
        }
        if (measured < MIN_VOICED_MS || blob.size < 1200) return;
        const wav = await toSpeechWav(blob);
        await transcribeAndReply(wav);
      } catch (err: unknown) {
        toast(errorMessage(err) || "录音转 WAV 失败", true);
      }
    })();
  };
  recorder.start(200);
  setButtonState("正在听…", true);
  setStatus("正在听你说话…");
}

function finishRecording() {
  if (!recorder) return;
  stopRecorder();
}

/**
 * 浏览器录到的是 webm/opus，Windows SAPI 只吃 WAV。这里在本地解码并
 * 重采样成 16 kHz 单声道 PCM，避免服务端为了转码再依赖 ffmpeg。
 */
async function toSpeechWav(blob: Blob) {
  const context = audioContext;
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

async function readError(response: Response) {
  try {
    const data = await response.json();
    return data?.error || data?.message || `HTTP ${response.status}`;
  } catch {
    return `HTTP ${response.status}`;
  }
}

async function uploadAudio(blob: Blob) {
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

async function replyWithText(text: string) {
  const input = $("#composerInput");
  if (!input) throw new Error("输入框不存在");
  input.value = text;
  if (state.streaming) throw new Error("上一条回复还在生成，请稍后再试");
  const before = messageCount();
  setStatus("已识别，正在发送…");
  if (state.sceneMode === "group") {
    await sendSceneMessage("normal");
  } else {
    await send("normal");
  }
  // 发送被前置条件拦下时不会产生新消息，此时不要朗读旧回复。
  if (!active || messageCount() <= before) return;
  const reply = lastAssistantMessage();
  if (!reply) return;
  currentAudio = await speakMessage(reply) as HTMLAudioElement | null;
  if (currentAudio) {
    currentAudio.addEventListener("ended", () => {
      currentAudio = null;
      ignoreUntil = performance.now() + 300;
    }, { once: true });
  }
}

async function runTranscript(text: string) {
  if (!active || busy) return;
  busy = true;
  setButtonState("识别中…", true);
  setStatus("正在识别语音…");
  try {
    await replyWithText(String(text || "").trim());
  } catch (err: unknown) {
    toast(errorMessage(err) || "语音处理失败", true);
  } finally {
    busy = false;
    if (active) setButtonState("语音中", true);
    setStatus("");
  }
}

async function transcribeAndReply(blob: Blob) {
  if (!active || busy) return;
  busy = true;
  setButtonState("识别中…", true);
  setStatus("正在识别语音…");
  try {
    const result = await uploadAudio(blob);
    const text = String(result.text || "").trim();
    if (!text) throw new Error("没有识别到内容");
    await replyWithText(text);
  } catch (err: unknown) {
    toast(errorMessage(err) || "语音处理失败", true);
  } finally {
    busy = false;
    if (active) setButtonState("语音中", true);
    setStatus("");
  }
}

function meterTick() {
  if (!active || !analyser) return;
  const now = performance.now();
  const data = new Uint8Array(analyser.fftSize);
  analyser.getByteTimeDomainData(data);
  let sum = 0;
  for (let i = 0; i < data.length; i += 1) {
    const value = (data[i] - 128) / 128;
    sum += value * value;
  }
  const level = Math.sqrt(sum / data.length);
  const audioPlaying = currentAudio && !currentAudio.paused && !currentAudio.ended;
  const threshold = audioPlaying ? BARGE_IN_THRESHOLD : SPEECH_THRESHOLD;
  const voiced = level > threshold && now >= ignoreUntil;

  if (audioPlaying && voiced) {
    bargeFrames += 1;
    if (bargeFrames >= 3) {
      stopSpeaking();
      currentAudio = null;
      bargeFrames = 0;
      toast("已打断朗读");
    }
    return;
  }
  bargeFrames = 0;

  if (voiced) {
    lastVoiceAt = now;
    if (recorder) voicedMs += FRAME_MS;
    else if (!busy) startRecorder();
  }
  if (!recorder) return;
  const elapsed = now - recordingStarted;
  if (elapsed > MAX_RECORD_MS || (elapsed > 420 && now - lastVoiceAt > SILENCE_MS)) {
    finishRecording();
  }
}

async function startVoice() {
  if (!navigator.mediaDevices?.getUserMedia || !window.MediaRecorder) {
    throw new Error("当前浏览器不支持麦克风录音");
  }
  if (!state.globalSettings?.services?.asr) {
    throw new Error("这个实例没有配置语音转写服务");
  }
  stream = await navigator.mediaDevices.getUserMedia({
    audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
  });
  audioContext = new (window.AudioContext || window.webkitAudioContext)();
  if (audioContext.state === "suspended") await audioContext.resume();
  const source = audioContext.createMediaStreamSource(stream);
  analyser = audioContext.createAnalyser();
  analyser.fftSize = 1024;
  analyser.smoothingTimeConstant = 0.2;
  source.connect(analyser);
  processor = audioContext.createScriptProcessor(4096, 1, 1);
  processor.onaudioprocess = (event: AudioProcessingEvent) => {
    if (!streaming) return;
    const pcm = floatToPcm16k(event.inputBuffer.getChannelData(0), audioContext!.sampleRate);
    if (streaming.open) {
      try {
        streaming.ws.send(pcm);
      } catch {}
    } else if (streaming.queue.length < 40) {
      streaming.queue.push(pcm);
    }
  };
  silentGain = audioContext.createGain();
  silentGain.gain.value = 0;
  source.connect(processor);
  processor.connect(silentGain);
  silentGain.connect(audioContext.destination);
  active = true;
  ignoreUntil = 0;
  setButtonState("语音中", true);
  meterTimer = window.setInterval(meterTick, FRAME_MS);
  toast("免提语音已开启：说完停顿约 1 秒自动发送，播放回复时开口可打断");
}

function stopVoice() {
  active = false;
  busy = false;
  window.clearInterval(meterTimer);
  meterTimer = 0;
  stopRecorder();
  stopStreaming();
  stopSpeaking();
  currentAudio = null;
  if (processor) {
    try {
      processor.disconnect();
    } catch {}
    processor.onaudioprocess = null;
    processor = null;
  }
  if (silentGain) {
    try {
      silentGain.disconnect();
    } catch {}
    silentGain = null;
  }
  stream?.getTracks().forEach((track) => track.stop());
  stream = null;
  analyser = null;
  if (audioContext) {
    void audioContext.close().catch(() => {});
    audioContext = null;
  }
  setButtonState("语音", false);
  setStatus("");
}

export function initVoice() {
  const el = button();
  if (!el) return;
  el.addEventListener("click", async () => {
    if (active) {
      stopVoice();
      toast("语音对话已关闭");
      return;
    }
    try {
      await startVoice();
    } catch (err: unknown) {
      stopVoice();
      toast(errorMessage(err) || "无法开启语音", true);
    }
  });
}
