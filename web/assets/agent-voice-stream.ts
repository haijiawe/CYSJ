// Agent 语音 · 流式 ASR WebSocket 会话。
import { apiUrl, readToken } from "./shared.ts";

export interface VoiceSession {
  ws: WebSocket;
  open: boolean;
  queue: Uint8Array<ArrayBuffer>[];
  finalText: string;
  finishRequested: boolean;
  done: boolean;
  heard: boolean;
  resolveDone: ((text: string | null) => void) | null;
}

export function sendVoicePcm(session: VoiceSession, pcm: Uint8Array<ArrayBuffer>) {
  if (session.open) {
    try {
      session.ws.send(pcm);
    } catch (_: unknown) {
      // 连接断了交给 finishStreaming 兜底，不在这里中断录音。
    }
  } else if (session.queue.length < 40) {
    session.queue.push(pcm);
  }
}

export function beginVoiceStream(opts: {
  onPartial: (text: string) => void;
  onPhase: (text: string) => void;
}): VoiceSession | null {
  if (!window.WebSocket) return null;
  const language = (navigator.language || "").toLowerCase().startsWith("zh") ? "Chinese" : "Auto";
  let ws: WebSocket;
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
    return null;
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
  ws.binaryType = "arraybuffer";
  ws.onopen = () => {
    session.open = true;
    for (const chunk of session.queue) ws.send(chunk);
    session.queue = [];
    if (session.finishRequested) ws.send("end");
  };
  ws.onmessage = (event: MessageEvent) => {
    let data: { type?: string; text?: string };
    try {
      data = JSON.parse(String(event.data));
    } catch (_: unknown) {
      return;
    }
    if (data.type === "partial" && data.text) {
      session.heard = true;
      opts.onPartial(String(data.text));
      opts.onPhase("识别中…");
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
  return session;
}

export function finishVoiceStream(session: VoiceSession | null): Promise<string | null> {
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

export function stopVoiceStream(session: VoiceSession | null) {
  if (!session) return;
  try {
    session.ws.close();
  } catch (_: unknown) {}
}