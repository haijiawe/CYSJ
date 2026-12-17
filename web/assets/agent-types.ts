// Agent 工作台的 API 领域类型。
//
// 形状按后端 AgentRun / ToolSpec / MCP 状态的实际序列化字段声明；
// 只覆盖前端读取的部分，动态观察结果保持 unknown，渲染前统一走 escapeHtml。

export type AgentStatus =
  | "running"
  | "completed"
  | "cancelled"
  | "max_steps"
  | "max_tool_calls"
  | "failed"
  | "timeout";

export interface AgentUsage {
  prompt_tokens?: number;
  completion_tokens?: number;
  cached_tokens?: number;
}

export interface AgentRunLimits {
  max_steps?: number;
  max_tool_calls?: number;
  allow_write?: boolean;
  allow_network?: boolean;
  allow_process?: boolean;
  allow_filesystem?: boolean;
  auto_repair?: boolean;
  max_repair_attempts?: number;
  tool_profile?: string;
}

export type AgentAction =
  | { type: "tool"; name: string; arguments: unknown }
  | { type: "finish"; answer: string }
  | { type: "invalid"; message: string }
  | { type: "denied"; name: string; reason: string };

export interface AgentStep {
  index: number;
  thought?: string | null;
  action: AgentAction;
  observation?: unknown;
  error?: string | null;
  duration_ms?: number;
}

export interface AgentRun {
  id: string;
  goal: string;
  status: AgentStatus | string;
  answer?: string | null;
  steps?: AgentStep[];
  usage?: AgentUsage;
  tool_calls?: number;
  error?: string | null;
  started_at_ms?: number;
  finished_at_ms?: number;
  limits?: AgentRunLimits | null;
}

export interface AgentTool {
  name: string;
  description?: string;
  input_schema?: unknown;
  permission?: "read" | "write" | string;
  capabilities?: string[];
  source?: "host" | "mcp" | string;
}

export interface AgentConversationTurn {
  role: "user" | "assistant";
  content: string;
}

export interface AgentApproval {
  approval_id: string;
  run_id: string;
  tool: string;
  arguments: unknown;
  step?: number;
  requested_at_ms?: number;
}

export interface McpOAuthState {
  authorized?: boolean;
}

export interface McpServer {
  name?: string;
  transport?: string;
  enabled?: boolean;
  permission?: "read" | "write" | string;
  tool_prefix?: string;
  tool_count?: number;
  oauth?: boolean;
  oauth_authorized?: boolean;
  connected?: boolean;
  last_error?: string | null;
}

export interface McpStatus {
  configured?: boolean;
  path?: string;
  config_error?: string;
  connected?: string[];
  failures?: string[];
  tools?: number;
  servers?: McpServer[];
  last_loaded_ms?: number;
}

export interface McpBackup {
  name?: string;
  modified_ms?: number;
  bytes?: number;
}

export interface McpResource {
  uri?: string;
  name?: string;
  description?: string;
  mimeType?: string;
  arguments?: Array<{ name?: string }>;
}

export interface McpPrompt {
  name?: string;
  description?: string;
  arguments?: Array<{ name?: string }>;
}

export interface McpInspectData {
  resources?: McpResource[];
  prompts?: McpPrompt[];
}

export interface TeamMemberResult {
  name?: string;
  status?: string;
  steps?: number;
  tool_calls?: number;
  answer?: string;
  error?: string;
}

export interface TeamRunResult {
  answer?: string;
  synthesis_error?: string;
  usage?: number;
  completed?: number;
  members?: TeamMemberResult[];
}

export interface AgentRunRequestBody {
  protocol: string;
  max_steps: number;
  max_tool_calls: number;
  allow_write: boolean;
  allow_network: boolean;
  allow_process: boolean;
  allow_filesystem: boolean;
  auto_repair: boolean;
  max_repair_attempts: number;
  profile: string;
  role: string;
  goal?: string;
  system?: string;
  denied_tools?: string[];
  actor_id?: string;
  chat_id?: string;
  history?: AgentConversationTurn[];
  /// 输入框附件；只传 id，服务端按 id 反查真实路径。
  attachments?: { id: string }[];
}

export type AgentStreamEvent = { run_id?: string } & (
  | { type: "started"; run_id: string; goal?: string; started_at_ms?: number; resumed?: boolean }
  | { type: "step"; step: AgentStep }
  | { type: "progress"; step?: number; phase?: string; tool?: string }
  | { type: "token"; step?: number; text?: string }
  | { type: "token_reset"; step?: number }
  | { type: "steered"; step?: number; text?: string }
  | { type: "checkpoint"; run: AgentRun }
  | { type: "finished"; run: AgentRun }
  | (AgentApproval & { type: "approval_required" })
  | { type: "error"; message?: string; run?: AgentRun }
);

/// 一次运行的提交体与输入框排队/待确认提交状态（纯类型，供 state/composer 复用，避免反向依赖 agent.ts）。
export type RunBody = AgentRunRequestBody;

export interface QueuedGoal {
  id: number;
  label: string;
  body: RunBody;
}

export interface PendingSubmit {
  body: RunBody;
  label: string;
  controller: AbortController;
  runId: string | null;
  startedAt: number;
}
