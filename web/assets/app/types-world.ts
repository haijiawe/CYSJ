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

export interface CustomField {
  key: string;
  value: string;
  note?: string;
}

export interface CharacterProfile {
  gender?: string;
  age?: string;
  species?: string;
  occupation?: string;
  appearance?: string;
  values?: string;
  goals?: string;
  fears?: string;
  secrets?: string;
  custom_fields?: CustomField[];
}

export interface SceneProfile {
  place?: string;
  time?: string;
  mood?: string;
  goal?: string;
  summary?: string;
  entry?: string;
  exit?: string;
  props?: string;
  danger?: string;
  custom_fields?: CustomField[];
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
  profile?: CharacterProfile;
  portrait_url?: string | null;
  turnaround_url?: string | null;
  [key: string]: unknown;
}

export interface CharacterAssetSummary {
  id: string;
  kind: string;
  label: string;
  bytes: number;
  updated_at_ms: number;
  url: string;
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
  scene_profile?: SceneProfile;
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

