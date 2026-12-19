// 工作台 · 驻团设定师的数据形状。
//
// 接口与 creator.ts 及其子模块共享；这里只放类型，不放逻辑。


/** 创作侧栏里由模型生成、结构随类型变化的对象，只声明界面真正读取的字段。 */
export interface CreatorBeat {
  text?: string;
  summary?: string;
  action?: string;
  kind?: string;
  branch?: string;
  [key: string]: unknown;
}

export interface CreatorEntry {
  keys?: string[];
  key?: string | string[];
  content?: string;
  comment?: string;
  kind?: string;
  tags?: string[];
  relations?: Array<{ target?: string; label?: string; note?: string }>;
  secondary_keys?: string[];
  constant?: boolean;
  priority?: number | string;
  evidence?: string;
  [key: string]: unknown;
}

export interface CreatorCustomField {
  key?: string;
  value?: string;
  note?: string;
  [key: string]: unknown;
}

export interface CreatorWorld {
  book_name?: string;
  genre?: string | string[];
  summary?: string;
  era?: string;
  tone?: string;
  tags?: string | string[];
  custom_fields?: CreatorCustomField[];
  entries?: CreatorEntry[];
  [key: string]: unknown;
}

export interface CreatorCharacter {
  name?: string;
  tagline?: string;
  description?: string;
  personality?: string;
  scenario?: string;
  first_mes?: string;
  mes_example?: string;
  tags?: string | string[];
  avatar_prompt?: string;
  role?: string;
  voice?: string;
  knows?: string[];
  unknown?: string[];
  playable?: boolean;
  tier?: string;
  identity?: string;
  aliases?: string[];
  evidence?: string;
  [key: string]: unknown;
}

export interface CreatorScene {
  name?: string;
  mode?: string;
  starter?: boolean;
  cast?: string[];
  place?: string;
  time?: string;
  scene?: string;
  goal?: string;
  entry?: string;
  exit?: string;
  opening?: string;
  speaker?: string;
  [key: string]: unknown;
}

export interface CreatorAct {
  act?: string;
  title?: string;
  summary?: string;
  beats?: CreatorBeat[];
  [key: string]: unknown;
}

export interface CreatorReviewIssue {
  severity?: string;
  kind?: string;
  target_type?: string;
  target_id?: string;
  field?: string;
  detail?: string;
  evidence?: string;
  fix?: string;
  [key: string]: unknown;
}

export interface CreatorStart {
  scene?: string;
  opening?: string;
  player_roles?: Array<{ id?: string; label?: string; description?: string; [key: string]: unknown }>;
  default_role?: string;
  suggested_actions?: string[];
  player_knows?: string[];
  [key: string]: unknown;
}

export interface CreatorMeta {
  source_chars?: number;
  coverage?: string;
  max_chapter_chars?: number;
  worldbook_warnings?: string[];
  unit_count?: number;
  world_entry_count?: number;
  character_count?: number;
  scene_count?: number;
  review_count?: number;
  [key: string]: unknown;
}

export interface CreatorDraft {
  book_name?: string;
  name?: string;
  tagline?: string;
  description?: string;
  personality?: string;
  scenario?: string;
  first_mes?: string;
  mes_example?: string;
  tags?: string | string[];
  avatar_prompt?: string;
  role?: string;
  voice?: string;
  knows?: string[];
  unknown?: string[];
  playable?: boolean;
  characters?: CreatorCharacter[];
  entries?: CreatorEntry[];
  world?: CreatorWorld;
  opening?: { speaker?: string; summary?: string; scene?: string; text?: string; beats?: CreatorBeat[] };
  beats?: CreatorBeat[];
  scene?: string | CreatorScene;
  title?: string;
  logline?: string;
  genre?: string[];
  outline?: CreatorAct[];
  scenes?: CreatorScene[];
  meta?: CreatorMeta;
  start?: CreatorStart;
  review?: CreatorReviewIssue[];
  issues?: unknown[];
  character_graph?: { characters?: CreatorCharacter[]; unresolved?: unknown[] };
}

export interface ResearchResult {
  url?: string;
  title?: string;
  snippet?: string;
  [key: string]: unknown;
}

export interface ResearchPage {
  text?: string;
  truncated?: boolean;
  [key: string]: unknown;
}

export interface CreatorCardData {
  kind: string;
  draft: CreatorDraft;
  raw?: string;
  brief?: string;
  projectId?: string;
  issues?: unknown[];
  ignoredReviewKeys?: string[];
  acceptedReviewKeys?: string[];
  persistPromise?: Promise<unknown>;
  [key: string]: unknown;
}

export interface CreatorResponse {
  kind?: string;
  draft?: CreatorDraft;
  raw?: string;
  issues?: unknown[];
  notes?: string;
  [key: string]: unknown;
}

export interface AppendOptions {
  projectId?: string;
  ignoredReviewKeys?: unknown[];
  acceptedReviewKeys?: unknown[];
  persist?: boolean;
  [key: string]: unknown;
}

export interface CreatorLastDraft {
  brief: string;
  kind: string;
  draft: CreatorDraft;
}

export interface NovelChapter {
  index?: number;
  title?: string;
  undo?: unknown;
  append?: boolean;
  [key: string]: unknown;
}

export interface NovelVersion {
  draft?: CreatorDraft;
  note?: string;
  saved_at_ms?: number;
  [key: string]: unknown;
}

export interface NovelProject {
  id?: string;
  title?: string;
  adopted_world?: string;
  chapter_count?: number;
  updated_at_ms?: number;
  draft?: CreatorDraft;
  review_state?: Record<string, string>;
  versions?: NovelVersion[];
  chapters?: NovelChapter[];
  [key: string]: unknown;
}

export interface NovelSearchHit {
  project_id?: string;
  title?: string;
  matched_in?: string;
  chapter_index?: number;
  chapter_title?: string;
  updated_at_ms?: number;
  snippet?: string;
  [key: string]: unknown;
}

export interface AgentDraftEntry {
  path?: string;
  name?: string;
  is_dir?: boolean;
  is_symlink?: boolean;
  bytes?: number;
  [key: string]: unknown;
}

export interface AgentWorkspaceResponse {
  path?: string;
  entries?: AgentDraftEntry[];
  [key: string]: unknown;
}

export interface AgentFileResponse {
  path?: string;
  bytes?: number;
  truncated?: boolean;
  content?: string;
  [key: string]: unknown;
}

export interface CreatorSceneResult {
  id?: string;
  name?: string;
  starter?: boolean;
  [key: string]: unknown;
}

export interface CreatorCharacterResult {
  id: string;
  name?: string;
  [key: string]: unknown;
}

export interface CreatorAdoptResult {
  world?: string;
  scenes?: CreatorSceneResult[];
  characters?: CreatorCharacterResult[];
  starter?: string;
  append?: boolean;
  chapter_index?: number;
  project_id?: string;
  [key: string]: unknown;
}
