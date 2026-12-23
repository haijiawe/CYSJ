// Agent 语音 · TTS 朗读请求、播放与打断控制。
import { assetUrl, errorMessage, postJSON, toast } from "./shared.ts";
import { applyOutputDevice } from "./agent-voice-devices.ts";
import { speakable } from "./agent-voice-audio.ts";

export function createVoiceTts(opts: {
  isActive: () => boolean;
  isBridgeStreaming: () => boolean;
  setPhase: (phase: string, text: string) => void;
  outputSelect: () => HTMLSelectElement | null;
}) {
  let currentAudio: HTMLAudioElement | null = null;
  let speakDone: ((text: string | null) => void) | null = null;
  let speakGeneration = 0;
  let ignoreUntil = 0;

  async function speak(text: string) {
    if (!opts.isActive()) return;
    const content = speakable(text);
    if (!content) {
      opts.setPhase("listening", "继续说吧…");
      return;
    }
    const generation = ++speakGeneration;
    opts.setPhase("speaking", "朗读中…");
    ignoreUntil = performance.now() + 300;
    try {
      const result = await postJSON("api/tts", { text: content });
      if (!opts.isActive() || generation !== speakGeneration) return;
      const audio = new Audio(assetUrl(result.url));
      currentAudio = audio;
      await applyOutputDevice(audio, opts.outputSelect());
      if (!opts.isActive() || generation !== speakGeneration) return;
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
      if (opts.isActive() && generation === speakGeneration) toast(errorMessage(err) || "朗读失败", true);
    } finally {
      if (opts.isActive() && generation === speakGeneration) {
        if (opts.isBridgeStreaming()) opts.setPhase("thinking", "等待任务…");
        else opts.setPhase("listening", "继续说吧…");
        ignoreUntil = performance.now() + 250;
      }
    }
  }

  function stop(manual = true) {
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
    if (manual && opts.isActive()) opts.setPhase("listening", "继续说吧…");
  }

  return {
    speak,
    stop,
    isPlaying: () => Boolean(currentAudio && !currentAudio.paused && !currentAudio.ended),
    ignoreUntil: () => ignoreUntil,
  };
}