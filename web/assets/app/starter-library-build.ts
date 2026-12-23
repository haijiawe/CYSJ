// 示例库落地：把示例包转换为世界书、角色卡和场景文本。

export interface PackWorldEntry {
  comment?: string;
  keys?: string[];
  constant?: boolean;
  content?: string;
  probability?: number;
  useProbability?: boolean;
}

export interface PackCharacter {
  name: string;
  tagline?: string;
  description?: string;
  personality?: string;
  scenario?: string;
  first_mes?: string;
  mes_example?: string;
  group_only_greetings?: string[];
  alternate_greetings?: string[];
  tags?: string[];
}

export interface PackScene {
  name?: string;
  time?: string;
  place?: string;
  weather?: string;
  hook?: string;
  pressure?: string;
  opening_speaker?: string;
  opening?: string;
  player_roles?: Array<string | { name?: string }>;
  approaches?: string[];
  complications?: string[];
  grounding?: string;
  hidden_fact?: string;
  fail_forward?: string;
}

export interface StarterPack {
  order: number;
  slug: string;
  title: string;
  genre: string;
  one_liner: string;
  player_fantasy?: string;
  tone?: string;
  scene: PackScene;
  world: { name?: string; entries?: PackWorldEntry[] };
  characters: PackCharacter[];
}

export function packTone(pack: StarterPack): string {
  const tone = pack.tone as unknown;
  if (Array.isArray(tone)) return tone.map((item) => String(item)).filter(Boolean).join("、");
  return String(tone || "");
}

export function buildWorldBook(pack: StarterPack): Record<string, unknown> {
  const tone = packTone(pack);
  const entries: Record<string, unknown> = {};
  (pack.world.entries || []).forEach((entry, index) => {
    const uid = index;
    entries[String(uid)] = {
      uid,
      key: Array.isArray(entry.keys) ? entry.keys : [],
      keysecondary: [],
      comment: String(entry.comment || `条目 ${index + 1}`),
      content: String(entry.content || ""),
      constant: Boolean(entry.constant),
      vectorized: false,
      selective: true,
      selectiveLogic: 0,
      addMemo: true,
      order: 100 - index * 10,
      position: 0,
      disable: false,
      excludeRecursion: false,
      preventRecursion: false,
      delayUntilRecursion: false,
      matchPersonaDescription: false,
      matchCharacterDescription: false,
      matchCharacterPersonality: false,
      matchCharacterDepthPrompt: false,
      matchScenario: false,
      matchCreatorNotes: false,
      probability: typeof entry.probability === "number" ? entry.probability : 100,
      useProbability: typeof entry.useProbability === "boolean" ? entry.useProbability : true,
      depth: 4,
      group: "",
      groupOverride: false,
      groupWeight: 100,
      scanDepth: null,
      ignoreBudget: false,
      caseSensitive: null,
    };
  });
  return {
    genre: pack.genre || "",
    summary: pack.one_liner || "",
    tone,
    tags: [pack.genre, tone].filter(Boolean),
    entries,
  };
}

export function uniqueCharacterName(base: string, used: Set<string>): string {
  const clean = base.trim() || "示例角色";
  if (!used.has(clean)) return clean;
  let candidate = `${clean}-示例`;
  let index = 2;
  while (used.has(candidate)) {
    candidate = `${clean}-示例${index}`;
    index += 1;
  }
  return candidate;
}

export function buildCharacterCard(pack: StarterPack, character: PackCharacter, savedName: string): Record<string, unknown> {
  return {
    id: "",
    name: savedName,
    description: String(character.description || ""),
    personality: String(character.personality || ""),
    scenario: String(character.scenario || ""),
    first_mes: String(character.first_mes || ""),
    mes_example: String(character.mes_example || ""),
    creator_notes: `次元世界示例 ${String(pack.order).padStart(2, "0")}｜${pack.title}｜${character.tagline || ""}`,
    system_prompt: "",
    post_history_instructions: "",
    alternate_greetings: Array.isArray(character.alternate_greetings) ? character.alternate_greetings : [],
    group_only_greetings: Array.isArray(character.group_only_greetings) ? character.group_only_greetings : [],
    tags: Array.isArray(character.tags) ? character.tags : [],
    creator: "次元世界示例",
    character_version: "1.0",
    extensions: {},
  };
}

export function roleNames(scene: PackScene): string {
  return (scene.player_roles || [])
    .map((role) => (typeof role === "string" ? role : role?.name || ""))
    .map((name) => name.trim())
    .filter(Boolean)
    .join(" / ");
}

export function buildScenario(pack: StarterPack): string {
  const scene = pack.scene || {};
  const approachLines = (scene.approaches || []).map((line) => `· ${line}`).join("\n");
  const complicationLines = (scene.complications || []).map((line) => `· ${line}`).join("\n");
  const lines = [
    "当前阶段：开荒。",
    `${scene.time || ""}。${scene.place || ""}。${scene.weather || ""}。`,
    scene.hook || "",
    "",
    scene.pressure || "",
    "",
    `场景空间与感官：${scene.grounding || ""}`,
    "可行做法：",
    approachLines,
    "可能变数（每场最多用一条）：",
    complicationLines,
    `本场隐藏事实（不主动说出，只在玩家验证时承认）：${scene.hidden_fact || ""}`,
    `失败向前：${scene.fail_forward || ""}`,
    "导演层：势力时钟只在玩家拖延、失败或回避时推进一格；随机预兆每场最多一条，不解释来源。",
    `玩家可扮演：${roleNames(scene)}。`,
  ];
  return lines.filter((line) => line !== undefined && line !== null).join("\n");
}
