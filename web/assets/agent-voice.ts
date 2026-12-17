// Agent 工作台 · 免提语音对话
//
// 目标不是“录一段再点发送”，而是把一轮完整对话接起来：
//   麦克风 → 能量 VAD → WebSocket 流式 ASR → 自动提交目标
//   → 等待 Agent 完成 → TTS 朗读 → 继续听下一句
//
// 朗读期间仍然监听麦克风；检测到用户开口会立刻停掉朗读并开始下一轮录音。
// 浏览器只允许用户点击后开麦，因此入口是一个显式的“语音”开关。
import {
  apiUrl,
  assetUrl,
  askToken,
  clearToken,
  errorMessage,
  getJSON,
  postJSON,
  readToken,
  toast,
  withToken,
} from "./shared.ts";

const SILENCE_MS = 900;
const MIN_VOICED_MS = 280;
const MAX_RECORD_MS = 30_000;
const SPEECH_THRESHOLD = 0.032;
const BARGE_IN_THRESHOLD = 0.05;
const FRAME_MS = 50;
const BARGE_FRAMES = 3;
const TTS_MAX_CHARS = 1_400;
const INPUT_DEVICE_KEY = "cysj_voice_input_device";
const OUTPUT_DEVICE_KEY = "cysj_voice_output_device";

const STATUS_LABELS: Record<string, string> = {
  completed: "已完成",
  running: "运行中",
  cancelled: "已取消",
  max_steps: "步数用尽",
  max_tool_calls: "工具调用用尽",
  failed: "失败",
  timeout: "超时",
};

interface AgentVoiceBridge {
  isStreaming(): boolean;
  submitGoal(text: string): boolean | void;
  currentAnswer?: () => string;
  currentStatus?: () => string;
  currentError?: () => string;
}

interface AgentRunVoiceEvent { run?: { status?: string; answer?: string; error?: string } }

let bridge: AgentVoiceBridge | null = null;
let button: HTMLButtonElement | null = null;
let label: HTMLElement | null = null;
let inputDeviceSelect: HTMLSelectElement | null = null;
let outputDeviceSelect: HTMLSelectElement | null = null;
let deviceHint: HTMLElement | null = null;
let deviceRefreshBtn: HTMLButtonElement | null = null;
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
let starting = false;
let startGeneration = 0;
let phase = "idle";

let micStream: MediaStream | null = null;
let audioContext: AudioContext | null = null;
let analyser: AnalyserNode | null = null;
let processor: ScriptProcessorNode | null = null;
let silentGain: GainNode | null = null;
let meterTimer = 0;

let recorder: MediaRecorder | null = null;
let chunks: BlobPart[] = [];
let recorderMime = "";
let recordingStarted = 0;
let lastVoiceAt = 0;
let voicedMs = 0;
let voicedFrames = 0;
let ignoreUntil = 0;
let bargeFrames = 0;

let streamSession: VoiceSession | null = null;
let currentAudio: HTMLAudioElement | null = null;
let speakDone: ((text: string | null) => void) | null = null;
let speakGeneration = 0;
let voiceTurn = false;
let approvalAnnounced = false;
let submitGuardTimer = 0;

function setPhase(next: string, text: string) {
  phase = next;
  if (!button) return;
  if (label) label.textContent = text;
  button.classList.toggle("is-listening", active && (next === "listening" || next === "recording"));
  button.classList.toggle("is-busy", active && (next === "transcribing" || next === "thinking" || next === "speaking"));
  button.setAttribute("aria-pressed", active ? "true" : "false");
  button.title = active
    ? "语音对话已开启：说完自动提交；朗读时开口可打断；再点一次关闭"
    : "语音对话：点击开启麦克风，说完自动提交；朗读回复时开口可打断";
}

function storedDeviceId(key: string) {
  try {
    return String(localStorage.getItem(key) || "").trim();
  } catch (_: unknown) {
    return "";
  }
}

function saveDeviceId(key: string, value: string) {
  try {
    if (value) localStorage.setItem(key, value);
    else localStorage.removeItem(key);
  } catch (_: unknown) {
    // 隐私模式下 localStorage 可能不可写；设备仍按当前会话使用。
  }
}

function fillDeviceSelect(select: HTMLSelectElement | null, devices: MediaDeviceInfo[], kind: "input" | "output", current: string) {
  if (!select) return;
  const defaultLabel = kind === "input" ? "系统默认麦克风" : "系统默认扬声器";
  select.replaceChildren();
  const fallback = document.createElement("option");
  fallback.value = "";
  fallback.textContent = defaultLabel;
  select.append(fallback);
  devices.forEach((device, index) => {
    // 未授权时 Chromium 会返回 deviceId 为空的占位设备；选它等于选默认设备，
    // 不能当成一个可选设备，否则列表里会出现两个“系统默认”。
    if (!String(device.deviceId || "").trim()) return;
    const option = document.createElement("option");
    option.value = device.deviceId;
    option.textContent = device.label?.trim() || `${kind === "input" ? "麦克风" : "扬声器"} ${index + 1}`;
    select.append(option);
  });
  const exists = [...select.options].some((option) => option.value === current);
  select.value = exists ? current : "";
}

async function refreshVoiceDevices() {
  if (!navigator.mediaDevices?.enumerateDevices) {
    if (deviceHint) deviceHint.textContent = "当前浏览器不支持枚举音频设备；仍会使用系统默认麦克风。";
    return;
  }
  try {
    const devices = await navigator.mediaDevices.enumerateDevices();
    const inputs = devices.filter((device) => device.kind === "audioinput");
    const outputs = devices.filter((device) => device.kind === "audiooutput");
    const selectableInputs = inputs.filter((device) => String(device.deviceId || "").trim());
    const selectableOutputs = outputs.filter((device) => String(device.deviceId || "").trim());
    const inputId = storedDeviceId(INPUT_DEVICE_KEY);
    const outputId = storedDeviceId(OUTPUT_DEVICE_KEY);
    fillDeviceSelect(inputDeviceSelect, inputs, "input", inputId);
    fillDeviceSelect(outputDeviceSelect, outputs, "output", outputId);
    if (deviceHint) {
      const bluetooth = [...selectableInputs, ...selectableOutputs].filter((device) =>
        /bluetooth|蓝牙|hands.?free|headset|耳机/i.test(device.label || ""),
      ).length;
      if (selectableInputs.length) {
        deviceHint.textContent = `已发现 ${selectableInputs.length} 个麦克风、${selectableOutputs.length} 个扬声器${bluetooth ? `，其中 ${bluetooth} 个像蓝牙设备` : ""}。蓝牙耳机在 Windows 配对后会自动出现在这里；朗读会走所选扬声器。`;
      } else if (selectableOutputs.length) {
        deviceHint.textContent = `没有可用的麦克风；已发现 ${selectableOutputs.length} 个扬声器${bluetooth ? "（含蓝牙）" : ""}。朗读会走所选扬声器；要语音输入，请先在 Windows 配对麦克风或耳机。`;
      } else {
        deviceHint.textContent =
          "浏览器没有返回可用的麦克风。蓝牙耳机请先在 Windows 设置 → 蓝牙和设备里配对，再点“刷新设备”；配对后麦克风和扬声器会出现在这里。";
      }
    }
  } catch (err: unknown) {
    if (deviceHint) deviceHint.textContent = `读取音频设备失败：${errorMessage(err)}`;
  }
}

function selectedInputId() {
  return String(inputDeviceSelect?.value || storedDeviceId(INPUT_DEVICE_KEY) || "").trim();
}

function selectedOutputId() {
  return String(outputDeviceSelect?.value || storedDeviceId(OUTPUT_DEVICE_KEY) || "").trim();
}

async function applyOutputDevice(audio: HTMLAudioElement) {
  const outputId = selectedOutputId();
  if (!audio || !outputId || typeof audio.setSinkId !== "function") return;
  try {
    await audio.setSinkId(outputId);
  } catch (err: unknown) {
    toast(`无法切换到所选扬声器，继续用系统默认：${errorMessage(err)}`, true);
  }
}

function readRms() {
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

function onAudioProcess(event: AudioProcessingEvent) {
  if (!active || phase !== "recording" || !streamSession) return;
  const pcm = floatToPcm16k(event.inputBuffer.getChannelData(0), audioContext!.sampleRate);
  if (streamSession.open) {
    try {
      streamSession.ws.send(pcm);
    } catch (_: unknown) {
      // 连接断了就交给 finishStreaming 的兜底逻辑，不在这里中断录音。
    }
  } else if (streamSession.queue.length < 40) {
    streamSession.queue.push(pcm);
  }
}

function beginStreaming() {
  if (streamSession || !active || !window.WebSocket) return;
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
  } catch (_: unknown) {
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
  streamSession = session;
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
    } catch (_: unknown) {
      return;
    }
    if (data.type === "partial" && data.text) {
      session.heard = true;
      setGoalValue(String(data.text));
      if (phase === "recording" || phase === "transcribing") setPhase(phase, "识别中…");
    } else if (data.type === "final" && data.text) {
      session.heard = true;
      session.finalText = String(data.text).trim();
    } else if (data.type === "done") {
      session.done = true;
      session.resolveDone?.(session.finalText || null);
    }
  };
  ws.onerror = () => {
    if (session.done) return;
    session.done = true;
    session.resolveDone?.(session.finalText || null);
  };
  ws.onclose = () => {
    if (session.done) return;
    session.done = true;
    session.resolveDone?.(session.finalText || null);
  };
}

function finishStreaming() {
  const session = streamSession;
  streamSession = null;
  if (!session) return Promise.resolve(null);
  return new Promise<string | null>((resolve) => {
    let settled = false;
    const done = (text: string | null) => {
      if (settled) return;
      settled = true;
      try {
        session.ws.close();
      } catch (_: unknown) {}
      resolve(String(text || "").trim() || null);
    };
    session.resolveDone = done;
    if (session.open) {
      session.finishRequested = true;
      try {
        session.ws.send("end");
      } catch (_: unknown) {
        done(session.finalText);
      }
    } else {
      session.finishRequested = true;
    }
    window.setTimeout(() => done(session.finalText), 12_000);
  });
}

function stopStreaming() {
  const session = streamSession;
  streamSession = null;
  if (!session) return;
  try {
    session.ws.close();
  } catch (_: unknown) {}
}

function pickRecorderMime() {
  const candidates = ["audio/webm;codecs=opus", "audio/webm", "audio/ogg;codecs=opus"];
  return candidates.find((mime) => window.MediaRecorder?.isTypeSupported?.(mime)) || "";
}

function startRecording() {
  if (!active || phase !== "listening" || recorder || !micStream) return;
  chunks = [];
  recorderMime = pickRecorderMime();
  try {
    recorder = recorderMime
      ? new MediaRecorder(micStream, { mimeType: recorderMime })
      : new MediaRecorder(micStream);
  } catch (err: unknown) {
    toast(`无法启动录音：${errorMessage(err)}`, true);
    setPhase("listening", "继续说吧…");
    return;
  }
  recordingStarted = performance.now();
  lastVoiceAt = recordingStarted;
  voicedMs = 0;
  voicedFrames = 0;
  bargeFrames = 0;
  recorder.ondataavailable = (event: BlobEvent) => {
    if (event.data?.size) chunks.push(event.data);
  };
  recorder.onstop = () => {
    const mime = recorder?.mimeType || recorderMime || "audio/webm";
    recorder = null;
    const blob = new Blob(chunks, { type: mime });
    chunks = [];
    void handleRecording(blob);
  };
  recorder.start(200);
  beginStreaming();
  setPhase("recording", "正在听…");
}

function stopRecording() {
  if (phase === "recording") setPhase("transcribing", "识别中…");
  if (recorder && recorder.state !== "inactive") {
    try {
      recorder.stop();
    } catch (_: unknown) {
      recorder = null;
    }
  }
}

async function handleRecording(blob: Blob) {
  if (!active) return;
  try {
    const streamed = await finishStreaming();
    if (!active) return;
    if (streamed) {
      await submitTranscript(streamed);
      return;
    }
    if (!blob || blob.size < 1_200) {
      setPhase("listening", "继续说吧…");
      return;
    }
    const wav = await toSpeechWav(blob);
    const result = await transcribeFile(wav);
    if (!active) return;
    const text = String(result?.text || "").trim();
    if (text) {
      await submitTranscript(text);
    } else {
      setPhase("listening", "没听清，再说一次");
    }
  } catch (err: unknown) {
    if (active) {
      toast(errorMessage(err) || "语音识别失败", true);
      setPhase("listening", "继续说吧…");
    }
  }
}

async function toSpeechWav(blob: Blob) {
  if (!audioContext) throw new Error("音频上下文已关闭");
  const decoded = await audioContext.decodeAudioData(await blob.arrayBuffer());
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

async function transcribeFile(blob: Blob) {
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

function setGoalValue(text: string) {
  const goal = document.getElementById("goal") as HTMLTextAreaElement | null;
  if (!goal) return;
  goal.value = text;
  goal.dispatchEvent(new Event("input", { bubbles: true }));
}

async function submitTranscript(text: string) {
  const clean = String(text || "").trim();
  if (!active) return;
  if (!clean) {
    setPhase("listening", "继续说吧…");
    return;
  }
  if (!bridge || bridge.isStreaming()) {
    setPhase("listening", "当前任务还没结束");
    toast("当前任务还在运行，等结束后再说。", true);
    return;
  }
  setGoalValue(clean);
  voiceTurn = true;
  approvalAnnounced = false;
  setPhase("thinking", "思考中…");
  const started = bridge.submitGoal(clean);
  if (!started) {
    voiceTurn = false;
    setPhase("listening", "继续说吧…");
    toast("任务没有启动，请检查运行设置。", true);
    return;
  }
  window.clearTimeout(submitGuardTimer);
  submitGuardTimer = window.setTimeout(() => {
    if (!active || !voiceTurn || phase !== "thinking") return;
    if (!bridge!.isStreaming()) {
      voiceTurn = false;
      setPhase("listening", "任务没有启动，再说一次");
    }
  }, 1_500);
}

function speakable(text: string) {
  let value = String(text || "");
  value = value.replace(/```[\s\S]*?```/g, " 代码块 ");
  value = value.replace(/`([^`]+)`/g, "$1");
  value = value.replace(/!\[[^\]]*\]\([^)]*\)/g, " ");
  value = value.replace(/\[([^\]]+)\]\([^)]*\)/g, "$1");
  value = value.replace(/https?:\/\/\S+/g, " 链接 ");
  value = value.replace(/[#>*_~|]+/g, " ");
  value = value.replace(/\s+/g, " ").trim();
  if (value.length > TTS_MAX_CHARS) value = `${value.slice(0, TTS_MAX_CHARS)}…`;
  return value;
}

async function speakText(text: string) {
  if (!active) return;
  const content = speakable(text);
  if (!content) {
    setPhase("listening", "继续说吧…");
    return;
  }
  const generation = ++speakGeneration;
  setPhase("speaking", "朗读中…");
  ignoreUntil = performance.now() + 300;
  try {
    const result = await postJSON("api/tts", { text: content });
    if (!active || generation !== speakGeneration) return;
    const audio = new Audio(assetUrl(result.url));
    currentAudio = audio;
    await applyOutputDevice(audio);
    if (!active || generation !== speakGeneration) return;
    await new Promise<void>((resolve) => {
      let settled = false;
      const done = () => {
        if (settled) return;
        settled = true;
        if (currentAudio === audio) currentAudio = null;
        if (speakDone === done) speakDone = null;
        resolve();
      };
      speakDone = done;
      audio.onended = done;
      audio.onerror = () => {
        toast("语音播放失败", true);
        done();
      };
      audio.play().catch((err: unknown) => {
        toast(`浏览器拦截了语音播放：${errorMessage(err)}`, true);
        done();
      });
    });
  } catch (err: unknown) {
    if (active && generation === speakGeneration) toast(errorMessage(err) || "朗读失败", true);
  } finally {
    if (active && generation === speakGeneration) {
      if (bridge?.isStreaming?.()) {
        setPhase("thinking", "等待任务…");
      } else {
        setPhase("listening", "继续说吧…");
      }
      ignoreUntil = performance.now() + 250;
    }
  }
}

function stopSpeaking(manual = true) {
  speakGeneration += 1;
  const audio = currentAudio;
  currentAudio = null;
  if (audio) {
    try {
      audio.pause();
      audio.currentTime = 0;
    } catch (_: unknown) {}
  }
  const done = speakDone;
  speakDone = null;
  done?.(null);
  if (manual && active) setPhase("listening", "继续说吧…");
}

function meterTick() {
  if (!active || !analyser || !bridge) return;
  const now = performance.now();
  const rms = readRms();
  const speaking = Boolean(currentAudio && !currentAudio.paused && !currentAudio.ended);

  if (speaking) {
    if (rms > BARGE_IN_THRESHOLD && now >= ignoreUntil) {
      bargeFrames += 1;
      if (bargeFrames >= BARGE_FRAMES) {
        bargeFrames = 0;
        stopSpeaking(false);
        toast("已打断朗读");
        if (bridge.isStreaming()) {
          setPhase("thinking", "等待任务…");
        } else {
          setPhase("listening", "正在听…");
          startRecording();
        }
      }
    } else {
      bargeFrames = 0;
    }
    return;
  }
  bargeFrames = 0;

  // TTS 生成阶段还没有 Audio 对象；这时开口也要能取消本轮朗读，
  // 否则用户要等合成完成才能插话。
  if (phase === "speaking" && !currentAudio) {
    if (rms > BARGE_IN_THRESHOLD && now >= ignoreUntil) {
      bargeFrames += 1;
      if (bargeFrames >= BARGE_FRAMES) {
        bargeFrames = 0;
        stopSpeaking(false);
        toast("已打断朗读");
        if (bridge.isStreaming()) {
          setPhase("thinking", "等待任务…");
        } else {
          setPhase("listening", "正在听…");
          startRecording();
        }
      }
    } else {
      bargeFrames = 0;
    }
    return;
  }

  if (phase === "recording") {
    if (rms > SPEECH_THRESHOLD) {
      voicedMs += FRAME_MS;
      lastVoiceAt = now;
    }
    const elapsed = now - recordingStarted;
    if (elapsed > MAX_RECORD_MS || (now - lastVoiceAt > SILENCE_MS && voicedMs >= MIN_VOICED_MS)) {
      stopRecording();
    }
    return;
  }

  if (phase !== "listening" || bridge.isStreaming()) return;
  if (rms > SPEECH_THRESHOLD) {
    voicedFrames += 1;
    if (voicedFrames >= 2) {
      voicedFrames = 0;
      startRecording();
    }
  } else {
    voicedFrames = 0;
  }
}

function stopAudioGraph() {
  if (meterTimer) {
    window.clearInterval(meterTimer);
    meterTimer = 0;
  }
  if (processor) {
    try {
      processor.disconnect();
    } catch (_: unknown) {}
    processor.onaudioprocess = null;
    processor = null;
  }
  if (silentGain) {
    try {
      silentGain.disconnect();
    } catch (_: unknown) {}
    silentGain = null;
  }
  micStream?.getTracks().forEach((track) => track.stop());
  micStream = null;
  analyser = null;
  if (audioContext) {
    void audioContext.close().catch((err: unknown) => { console.warn("后台操作失败，已忽略", err); });
    audioContext = null;
  }
}

async function startVoice() {
  if (active || starting) return;
  const generation = ++startGeneration;
  starting = true;
  if (button) button.disabled = true;
  try {
    if (!navigator.mediaDevices?.getUserMedia || !window.MediaRecorder) {
      throw new Error("当前浏览器不支持麦克风录音");
    }
    const settings = await getJSON("api/settings");
    if (generation !== startGeneration) return;
    if (!settings?.services?.asr) throw new Error("这个实例没有配置语音转写服务");
    if (!settings?.services?.tts) throw new Error("这个实例没有配置语音合成服务");
    if (!bridge) throw new Error("语音桥接没有初始化");
    if (bridge.isStreaming()) throw new Error("当前任务还在运行，等结束后再开语音");

    micStream = await navigator.mediaDevices.getUserMedia({
      audio: {
        deviceId: selectedInputId() ? { exact: selectedInputId() } : undefined,
        echoCancellation: true,
        noiseSuppression: true,
        autoGainControl: true,
      },
    }).catch(async (err: unknown) => {
      if (generation !== startGeneration) return null;
      if (!selectedInputId()) throw err;
      toast(`所选麦克风不可用，改用系统默认：${errorMessage(err)}`, true);
      saveDeviceId(INPUT_DEVICE_KEY, "");
      if (inputDeviceSelect) inputDeviceSelect.value = "";
      return navigator.mediaDevices.getUserMedia({
        audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
      });
    });
    if (generation !== startGeneration || !micStream) {
      micStream?.getTracks().forEach((track) => track.stop());
      micStream = null;
      return;
    }
    // 授权后再枚举一次，浏览器这时才允许显示“蓝牙耳机”等真实设备名。
    void refreshVoiceDevices();
    audioContext = new (window.AudioContext || window.webkitAudioContext)();
    if (audioContext.state === "suspended") await audioContext.resume();
    if (generation !== startGeneration) {
      stopAudioGraph();
      return;
    }
    const source = audioContext.createMediaStreamSource(micStream);
    analyser = audioContext.createAnalyser();
    analyser.fftSize = 1024;
    analyser.smoothingTimeConstant = 0.2;
    source.connect(analyser);
    processor = audioContext.createScriptProcessor(4096, 1, 1);
    processor.onaudioprocess = onAudioProcess;
    silentGain = audioContext.createGain();
    silentGain.gain.value = 0;
    source.connect(processor);
    processor.connect(silentGain);
    silentGain.connect(audioContext.destination);

    active = true;
    phase = "listening";
    voiceTurn = false;
    approvalAnnounced = false;
    voicedFrames = 0;
    meterTimer = window.setInterval(meterTick, FRAME_MS);
    setPhase("listening", "正在听…");
    toast("语音对话已开启：说完停顿约 1 秒自动提交，朗读时开口可打断");
  } catch (err: unknown) {
    if (generation !== startGeneration) return;
    stopAudioGraph();
    active = false;
    phase = "idle";
    setPhase("idle", "语音");
    toast(errorMessage(err) || "无法开启语音", true);
  } finally {
    if (generation === startGeneration) {
      starting = false;
      if (button) button.disabled = false;
    }
  }
}

function stopVoice(message = "") {
  startGeneration += 1;
  const wasWorking = active || starting;
  active = false;
  starting = false;
  if (button) button.disabled = false;
  if (!wasWorking && !recorder && !audioContext && !meterTimer) {
    if (message) toast(message);
    return;
  }
  window.clearTimeout(submitGuardTimer);
  submitGuardTimer = 0;
  voiceTurn = false;
  stopStreaming();
  stopSpeaking(false);
  if (recorder && recorder.state !== "inactive") {
    try {
      recorder.stop();
    } catch (_: unknown) {}
  }
  recorder = null;
  chunks = [];
  stopAudioGraph();
  setPhase("idle", "语音");
  if (message) toast(message);
}

function onAgentStarted() {
  if (active && voiceTurn) setPhase("thinking", "思考中…");
}

function onAgentApproval() {
  if (!active || !voiceTurn || approvalAnnounced) return;
  approvalAnnounced = true;
  void speakText("这次操作需要你在页面上确认，确认后我会继续。");
}

function onAgentFinished(event: CustomEvent<AgentRunVoiceEvent>) {
  if (!active || !voiceTurn) return;
  voiceTurn = false;
  window.clearTimeout(submitGuardTimer);
  submitGuardTimer = 0;
  const run = event.detail?.run;
  const status = String(run?.status || bridge?.currentStatus?.() || "");
  const answer = String(run?.answer || bridge?.currentAnswer?.() || "").trim();
  if (status === "completed" && answer) {
    void speakText(answer);
    return;
  }
  if (status === "cancelled") {
    setPhase("listening", "已取消，继续说吧");
    return;
  }
  const error = String(run?.error || bridge?.currentError?.() || "").trim();
  void speakText(error || `任务${STATUS_LABELS[status] || "结束"}。`);
}

function onAgentError(event: CustomEvent<AgentRunVoiceEvent>) {
  if (!active || !voiceTurn) return;
  voiceTurn = false;
  window.clearTimeout(submitGuardTimer);
  submitGuardTimer = 0;
  void speakText(event.detail?.run?.error || "运行异常。");
}

export function initAgentVoice(agentBridge: AgentVoiceBridge) {
  bridge = agentBridge;
  button = document.getElementById("agentVoiceBtn") as HTMLButtonElement | null;
  label = document.getElementById("agentVoiceLabel");
  inputDeviceSelect = document.getElementById("voiceInputDevice") as HTMLSelectElement | null;
  outputDeviceSelect = document.getElementById("voiceOutputDevice") as HTMLSelectElement | null;
  deviceHint = document.getElementById("voiceDeviceHint");
  deviceRefreshBtn = document.getElementById("refreshVoiceDevices") as HTMLButtonElement | null;
  if (!button) return;
  button.addEventListener("click", () => {
    if (active) {
      stopVoice("语音对话已关闭");
      return;
    }
    void startVoice();
  });
  inputDeviceSelect?.addEventListener("change", () => {
    saveDeviceId(INPUT_DEVICE_KEY, inputDeviceSelect!.value);
    if (active) {
      stopVoice("麦克风已切换，请重新开启语音");
    }
  });
  outputDeviceSelect?.addEventListener("change", () => {
    saveDeviceId(OUTPUT_DEVICE_KEY, outputDeviceSelect!.value);
  });
  deviceRefreshBtn?.addEventListener("click", () => void refreshVoiceDevices());
  navigator.mediaDevices?.addEventListener?.("devicechange", () => void refreshVoiceDevices());
  void refreshVoiceDevices();
  window.addEventListener("cysj:agent-started", onAgentStarted);
  window.addEventListener("cysj:agent-approval", onAgentApproval);
  window.addEventListener("cysj:agent-finished", (event) => onAgentFinished(event as unknown as CustomEvent<AgentRunVoiceEvent>));
  window.addEventListener("cysj:agent-error", (event) => onAgentError(event as unknown as CustomEvent<AgentRunVoiceEvent>));
  const releaseVoice = () => stopVoice();
  window.addEventListener("pagehide", releaseVoice);
  window.addEventListener("beforeunload", releaseVoice);
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "hidden") releaseVoice();
  });
  setPhase("idle", "语音");
}
