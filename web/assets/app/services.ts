// 工作台 · 共享服务面板：TTS、翻译、配图与向量
import { assetUrl, escapeHtml, getJSON, html, postJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { chatPath, messageText } from "./format.ts";
import type { ChatMessage } from "./types.ts";

interface VectorHit { score: number; text: string; }

export function lastAssistantMessage() {
  const messages = state.sceneMode === "group"
    ? state.groupChat?.messages || []
    : state.chat?.messages || [];
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const msg = messages[i];
    if (!msg.is_user && !msg.is_system && messageText(msg).trim()) return msg;
  }
  return null;
}

function voiceForMessage(msg: ChatMessage | null) {
  const selected = $("#ttsVoice")?.value || "";
  if (selected) return selected;
  if (state.sceneMode === "group") {
    const speakerId = msg?.extra?.speaker_id;
    const byId = (state.characters || []).find((card) => card.id === speakerId);
    const byName = (state.characters || []).find((card) => card.name === msg?.name);
    return byId?.voice || byName?.voice || null;
  }
  return state.character?.voice || null;
}

export function renderServiceBadges() {
  const services = state.globalSettings?.services || {};
  const tts = $("#ttsBadge");
  const image = $("#imageBadge");
  const vector = $("#vectorBadge");
  if (tts) {
    tts.textContent = services.tts ? "已配置" : "未配置";
    tts.classList.toggle("warn", !services.tts);
  }
  if (image) {
    image.textContent = services.image ? "已配置" : "未配置";
    image.classList.toggle("warn", !services.image);
  }
  if (vector) {
    vector.textContent = services.embedding ? "可索引" : "未配置";
    vector.classList.toggle("warn", !services.embedding);
  }
}

/** 朗读一条消息；返回播放中的 HTMLAudioElement，调用方可以暂停以实现打断。 */
export async function speakMessage(msg: ChatMessage | null) {
  if (!msg) throw new Error("没有可朗读的回复");
  const text = messageText(msg);
  if (!text.trim()) throw new Error("这条消息没有可朗读的文本");
  const result = await postJSON<{ url: string }>("api/tts", {
    text,
    voice: voiceForMessage(msg),
  });
  const audio = $<HTMLAudioElement>("#ttsAudio");
  audio.src = assetUrl(result.url);
  audio.hidden = false;
  audio.dataset.voiceMessage = "1";
  let blocked = false;
  await audio.play().catch((err: unknown) => {
    blocked = true;
    console.warn("音频播放被浏览器拦截", err);
  });
  if (blocked) toast("语音已生成；浏览器拦截了自动播放，请点音频控件播放");
  return audio;
}

export function stopSpeaking() {
  const audio = $<HTMLAudioElement>("#ttsAudio");
  if (!audio) return;
  audio.pause();
  audio.currentTime = 0;
}

export async function speakLast() {
  const msg = lastAssistantMessage();
  if (!msg) throw new Error("没有可朗读的回复");
  await speakMessage(msg);
  toast("语音已生成");
}

export async function translateLast() {
  const msg = lastAssistantMessage();
  if (!msg) throw new Error("没有可翻译的回复");
  const result = await postJSON("api/translate", {
    text: messageText(msg),
    target_language: $("#translateTarget")?.value || "简体中文",
  });
  $("#translateOutput").value = result.text;
  toast("译文已生成");
}

export async function generateSceneImage() {
  let prompt = $("#imagePrompt")?.value?.trim() || "";
  if (!prompt) {
    const msg = lastAssistantMessage();
    prompt = msg ? messageText(msg).slice(0, 600) : "";
  }
  if (!prompt) throw new Error("先写提示词，或至少有一条回复");
  const result = await postJSON("api/images/generate", { prompt, size: "1024x1024" });
  const wrap = $("#imageResult");
  const img = $("#imageOutput");
  img.src = result.remote ? result.url : assetUrl(result.url);
  wrap.hidden = false;
  toast("图像已生成");
}

export async function indexVectors() {
  if (!state.character || !state.chatId) throw new Error("先选择角色与会话");
  const result = await postJSON(`${chatPath()}/vectors/index`, {});
  toast(`已索引 ${result.entries} 段记忆`);
  await vectorStatus();
}

export async function vectorStatus() {
  if (!state.character || !state.chatId) throw new Error("先选择角色与会话");
  const result = await getJSON(`${chatPath()}/vectors/status`);
  $("#vectorBadge").textContent = `${result.entries} 段`;
  toast(`向量索引：${result.entries} 段 · ${result.model || "未建立"}`);
}

export async function vectorSearch() {
  if (!state.character || !state.chatId) throw new Error("先选择角色与会话");
  const query = $("#vectorQuery")?.value?.trim();
  if (!query) throw new Error("先写检索句");
  const result = await postJSON(`${chatPath()}/vectors/search`, { query, top_k: 5 });
  const hits = result.hits || [];
  $("#vectorHits").innerHTML = html`${hits.length
    ? hits.map((hit: VectorHit) => html`<div class="vector-hit"><b>${(hit.score * 100).toFixed(1)}%</b><span>${hit.text}</span></div>`)
    : html`<div class="field-text dim">没有命中；先重建索引。</div>`}`;
}
