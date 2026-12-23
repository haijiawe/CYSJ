// Agent 语音 · 与外部桥接和运行事件共享的类型。
export interface AgentVoiceBridge {
  isStreaming(): boolean;
  submitGoal(text: string): boolean | void;
  currentAnswer?: () => string;
  currentStatus?: () => string;
  currentError?: () => string;
}

export interface AgentRunVoiceEvent {
  run?: { status?: string; answer?: string; error?: string };
}