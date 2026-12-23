// 工作台领域类型 · 模型、会话、上下文与全局配置。
import type { CustomField, GroupRecord } from "./types-world.ts";

export interface ModelCatalogEntry {
  id: string;
  display_name?: string | null;
  owned_by?: string | null;
  context_length?: number | null;
  context_window?: number | null;
  max_input_tokens?: number | null;
  max_output_tokens?: number | null;
  created?: number | null;
  created_at?: string | null;
  object?: string | null;
  type?: string | null;
  magpie_label?: string | null;
  reasoning?: boolean;
  reasoning_levels?: string[];
  tool_call?: boolean;
  supported_parameters?: string[];
  input_modalities?: string[];
  output_modalities?: string[];
  native_endpoints?: string[];
  pricing?: Record<string, string>;
  [key: string]: unknown;
}

export interface UsageSummary {
  total_tokens?: number;
  prompt_tokens?: number;
  completion_tokens?: number;
  cached_tokens?: number;
  requests?: number;
  day_index?: number;
  by_model?: Record<string, UsageSummary>;
  by_kind?: Record<string, UsageSummary>;
  [key: string]: unknown;
}

export interface Usage {
  prompt_tokens?: number;
  completion_tokens?: number;
  cached_tokens?: number;
  daily_token_limit?: number;
  remaining_tokens?: number;
  utc_day_index?: number;
  summary?: UsageSummary;
  [key: string]: unknown;
}

export interface StoryBlock {
  kind: "scene" | "action" | "dialogue" | "thought";
  speaker?: string;
  text: string;
}

export interface NovelStory {
  blocks: StoryBlock[];
  choices: string[];
}

export interface SceneCamera {
  shot?: string;
  focus?: string;
  sound?: string;
  light?: string;
  movement?: string;
}

export interface MessageExtra {
  story_day?: number;
  narrator?: boolean;
  speaker_id?: string;
  scene?: string;
  dimworld_hidden?: boolean;
  dimworld_camera?: SceneCamera;
  dimworld_emotion?: string;
  dimworld_usage?: Usage;
  dimworld_reasoning?: string;
  dimworld_turn_type?: string;
  dimworld_thread?: string;
  dimworld_aside_to?: string;
  dimworld_reply_to?: string;
  dimworld_story?: NovelStory;
  [key: string]: unknown;
}

/** 后端 /api/regex-rules 的一条规则。display_only 的规则由前端渲染时执行。 */
export interface RegexRuleRecord {
  id: string;
  name: string;
  pattern: string;
  replacement: string;
  enabled?: boolean;
  target?: "user_input" | "assistant" | "slash_command" | "both" | "world_info" | "reasoning";
  min_depth?: number;
  max_depth?: number;
  display_only?: boolean;
  prompt_only?: boolean;
  run_on_edit?: boolean;
  [key: string]: unknown;
}

export interface ChatMessage {
  /** 消息级 id，服务端给的；老文件可能是 `idx-<下标>`，缺了只能退回用下标定位。 */
  id?: string;
  name?: string;
  is_user?: boolean;
  is_system?: boolean;
  send_date?: string;
  mes?: string;
  extra?: MessageExtra;
  swipes?: string[];
  swipe_id?: number;
  swipe_info?: unknown[];
  actions?: QuickReplyAction[];
  [key: string]: unknown;
}

export interface BeatCard {
  driver?: string;
  want?: string;
  obstacle?: string;
  tactic?: string;
  subtext?: string;
  knowledge_gap?: string;
  change?: string;
  exit_pressure?: string;
  [key: string]: unknown;
}

export interface BeatMemory {
  turn?: number;
  latest?: BeatCard;
  [key: string]: unknown;
}

export interface MindCard {
  turn?: number;
  desire?: string;
  fear?: string;
  secret?: string;
  stance?: string;
  mood?: string;
  unresolved?: string;
  knowledge_gap?: string;
  self_authored?: boolean;
  [key: string]: unknown;
}

export interface OffscreenBeat {
  name?: string;
  action?: string;
  intent?: string;
  turn?: number;
  ticks?: number;
  history?: string[];
  [key: string]: unknown;
}

export interface ChatHeader {
  chat_metadata?: {
    greeting_index?: number;
    dimworld_perspective?: string;
    dimworld_director?: {
      turns_in_scene?: number;
      present?: string[];
      offscreen?: OffscreenBeat[];
      [key: string]: unknown;
    };
    dimworld_beat?: BeatMemory;
    dimworld_group_beat?: { actors?: Record<string, BeatMemory> };
    dimworld_mind?: { actors?: Record<string, MindCard> };
    dimworld_scene_state?: {
      location?: string;
      actor_locations?: Record<string, string>;
      present?: string[];
      [key: string]: unknown;
    };
    [key: string]: unknown;
  };
  user_name?: string;
  character_name?: string;
  [key: string]: unknown;
}

export interface InstructTemplate {
  enabled?: boolean;
  system_prefix?: string;
  system_suffix?: string;
  user_prefix?: string;
  user_suffix?: string;
  assistant_prefix?: string;
  assistant_suffix?: string;
  [key: string]: unknown;
}

export interface ChatRecord {
  header?: ChatHeader;
  messages?: ChatMessage[];
  author_note?: string;
  author_note_interval?: number;
  author_note_position?: string;
  author_note_role?: string;
  instruct?: InstructTemplate;
  logit_bias?: string;
  persona_description?: string;
  persona_id?: string;
  reasoning_effort?: string;
  scenario_override?: string;
  system_prompt_override?: string;
  user_name?: string;
  world_id?: string;
  [key: string]: unknown;
}

/**
 * 分页读会话的响应：带 `?tail=` / `?offset=&limit=` 时服务端回这个，
 * 不再是整份 `ChatRecord`。`total` 是整份会话的条数，`messages` 只是这一段。
 */
export interface ChatPage {
  header?: ChatHeader;
  total: number;
  offset: number;
  messages: ChatMessage[];
}

/**
 * 改一条消息的回执：服务端只回改动的那条和改动后的总条数，
 * 前端据此就地替换，不必把整份会话重新拉一遍。
 */
export interface MessageWriteResponse {
  ok: boolean;
  total: number;
  message?: ChatMessage;
}

export interface ChatSettings {
  hidden?: boolean;
  disabled_world_info?: Array<string | number>;
  memory_summary?: string;
  prompt_order?: string[];
  custom_prompts?: CustomPromptEntry[];
  instruct?: InstructTemplate;
  [key: string]: unknown;
}

export interface WorldRelation {
  target: string;
  label: string;
  note?: string;
}

export interface WorldEntry {
  uid?: number;
  key?: string[];
  keys?: string[];
  keysecondary?: string[];
  comment?: string;
  content?: string;
  constant?: boolean;
  disable?: boolean;
  vectorized?: boolean;
  selective?: boolean;
  selectiveLogic?: number;
  addMemo?: boolean;
  order?: number;
  position?: number | string;
  depth?: number;
  role?: number;
  priority?: number;
  probability?: number;
  useProbability?: boolean;
  excludeRecursion?: boolean;
  preventRecursion?: boolean;
  delayUntilRecursion?: boolean | number | string;
  matchPersonaDescription?: boolean;
  matchCharacterDescription?: boolean;
  matchCharacterPersonality?: boolean;
  matchCharacterDepthPrompt?: boolean;
  matchScenario?: boolean;
  matchCreatorNotes?: boolean;
  ignoreBudget?: boolean;
  sticky?: number;
  cooldown?: number;
  delay?: number;
  automation_id?: string;
  automationId?: string;
  secondary_keys?: string[];
  kind?: string;
  summary?: string;
  tags?: string[];
  custom_fields?: CustomField[];
  relations?: WorldRelation[];
  [key: string]: unknown;
}

export interface Persona {
  id: string;
  name: string;
  description: string;
  [key: string]: unknown;
}

export interface RecentChatHit {
  kind?: "group" | "chat" | string;
  owner_name?: string;
  owner?: string;
  character_id?: string;
  chat_id?: string;
  title?: string;
  updated_at_ms?: number;
  snippet?: string;
  [key: string]: unknown;
}

export interface ChatSearchHit extends RecentChatHit {}

export interface QuickReplyAction {
  label?: string;
  action?: string;
  text?: string;
  [key: string]: unknown;
}

export interface QuickReply {
  label?: string;
  text?: string;
  action?: string;
  automation_id?: string;
  automationId?: string;
  [key: string]: unknown;
}

export interface ContextStats {
  total_tokens?: number;
  system_tokens?: number;
  memory_tokens?: number;
  world_info_tokens?: number;
  history_tokens?: number;
  dropped_history?: number;
  examples_trimmed?: number;
  [key: string]: unknown;
}

export interface ActivatedWorldInfo {
  label?: string;
  [key: string]: unknown;
}

export interface MemoryHit {
  owner?: string;
  reason?: string;
  text?: string;
  tokens?: number;
  score?: number;
  [key: string]: unknown;
}

export interface ContextInfo {
  stats?: ContextStats;
  budget_tokens?: number;
  activated_world_info?: ActivatedWorldInfo[];
  messages?: Array<{ role?: string; content?: string }>;
  memory?: MemoryHit[];
  /** 预览实际读了会话的哪一段。长会话只读尾巴，`truncated` 说明前面还有没算进去的。 */
  preview_window?: {
    total: number;
    offset: number;
    shown: number;
    truncated: boolean;
  };
  [key: string]: unknown;
}

export interface GroupSession {
  group?: GroupRecord;
  chat?: ChatRecord;
  chatId?: string;
  context?: ContextInfo;
  [key: string]: unknown;
}

export interface ServerInfo {
  model?: string;
  api_base?: string;
  max_context?: number;
  summary_trigger_ratio?: number;
  summary_keep_ratio?: number;
  summary_min_new_ratio?: number;
  embedding_provider?: string;
  embedding_model?: string;
  services?: {
    tts?: boolean;
    image?: boolean;
    embedding?: boolean;
    asr?: boolean;
    [key: string]: unknown;
  };
  [key: string]: unknown;
}

export interface CustomPromptEntry {
  id: string;
  name: string;
  content: string;
  role: string;
  section: string;
  position: string;
  order: number;
  depth: number | null;
  enabled: boolean;
  [key: string]: unknown;
}

export interface PromptSection {
  id: string;
  label: string;
  [key: string]: unknown;
}

export interface GlobalSettings {
  model?: string;
  api_base?: string;
  provider?: string;
  defaults?: ChatSettings;
  prompt_sections?: PromptSection[];
  prompt_order?: string[];
  instruct?: InstructTemplate;
  services?: {
    tts?: boolean;
    image?: boolean;
    embedding?: boolean;
    asr?: boolean;
    [key: string]: unknown;
  };
  max_context?: number;
  scan_depth?: number;
  world_info_min_activations?: number;
  world_info_min_activations_depth_max?: number;
  world_info_budget_ratio?: number;
  [key: string]: unknown;
}
