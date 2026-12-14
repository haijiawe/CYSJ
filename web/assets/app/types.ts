// 工作台领域类型。
//
// 这些形状来自后端 JSON 和工作台实际读取的字段，不追求覆盖后端全部字段：
// 只声明前端真正依赖的部分，其余动态字段保留在 `meta` / 索引签名里。
// 这样比整对象宽泛类型更容易发现拼写错误，也不会把接口形状散落在各个模块。

export interface DepthPrompt {
  prompt?: string;
  depth?: number;
  role?: string;
}

export interface CharacterCard {
  id: string;
  name: string;
  creator?: string;
  character_version?: string;
  tags?: string[];
  description?: string;
  personality?: string;
  scenario?: string;
  first_mes?: string;
  alternate_greetings?: string[];
  group_only_greetings?: string[];
  mes_example?: string;
  creator_notes?: string;
  system_prompt?: string;
  post_history_instructions?: string;
  depth_prompt?: DepthPrompt | null;
  character_book?: Record<string, unknown> | null;
  regex_scripts?: unknown[];
  avatar_url?: string;
  has_avatar?: boolean;
  has_custom_avatar?: boolean;
  voice?: string | null;
  [key: string]: unknown;
}

export interface MemoryPolicy {
  auto_extract?: boolean;
  auto_scene?: boolean;
  allow_character?: boolean;
  allow_group_private?: boolean;
}

export interface ActorRecord {
  id: string;
  kind?: string;
  display_name?: string;
  faction?: string;
  goal?: string;
  model?: string;
  reasoning_effort?: string;
  world_id?: string | null;
  auto_speak?: boolean;
  memory_policy?: MemoryPolicy;
  [key: string]: unknown;
}

export interface WorldRecord {
  name: string;
  entries?: number;
  [key: string]: unknown;
}

export interface GroupMetadata {
  novel?: {
    completed_at_ms?: number;
    [key: string]: unknown;
  };
  [key: string]: unknown;
}

export interface GroupRecord {
  id: string;
  name: string;
  scene_name?: string;
  world_id?: string | null;
  members?: string[];
  metadata?: GroupMetadata;
  speaker_strategy?: string;
  scenario?: string;
  [key: string]: unknown;
}

export interface SceneRecord {
  id: string;
  type: "character" | "group";
  characterId?: string;
  group?: GroupRecord;
  title: string;
  subtitle?: string;
  worldId?: string | null;
  castIds?: string[];
  mode?: "single" | "group";
  completed?: boolean;
  /// 场景状态里由后端返回的舞台字段。
  cast?: string[];
  place?: string;
  time?: string;
  goal?: string;
  opening?: string;
  starter?: string;
  scene?: string;
  name?: string;
  entry?: string;
  exit?: string;
  [key: string]: unknown;
}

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

export interface ChatMessage {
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
      weather?: string;
      clock_minutes?: number;
      day?: number;
      time_of_day?: string;
      location_weather?: Record<string, string>;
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
  preset_name?: string;
  reasoning_effort?: string;
  scenario_override?: string;
  system_prompt_override?: string;
  user_name?: string;
  world_id?: string;
  [key: string]: unknown;
}

export interface ChatSettings {
  hidden?: boolean;
  disabled_world_info?: Array<string | number>;
  memory_summary?: string;
  preset_name?: string;
  prompt_order?: string[];
  custom_prompts?: CustomPromptEntry[];
  instruct?: InstructTemplate;
  /** 换一次地点花掉的故事分钟数；null/缺省用 20。 */
  travel_minutes?: number | null;
  /** 是否启用故事时钟；默认 false，只按场景和事件推进。 */
  story_time_enabled?: boolean;
  [key: string]: unknown;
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
  [key: string]: unknown;
}

export interface Persona {
  id: string;
  name: string;
  description: string;
  [key: string]: unknown;
}

export interface PresetRecord {
  name: string;
  system_prefix?: string;
  system_suffix?: string;
  user_prefix?: string;
  user_suffix?: string;
  assistant_prefix?: string;
  assistant_suffix?: string;
  enabled?: boolean;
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

export interface ExpressionItem {
  emotion?: string;
  url?: string;
  [key: string]: unknown;
}

export interface ExpressionSet {
  character_id?: string;
  items?: ExpressionItem[];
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
  max_context?: number;
  summary_trigger_ratio?: number;
  summary_keep_ratio?: number;
  summary_min_new_ratio?: number;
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
