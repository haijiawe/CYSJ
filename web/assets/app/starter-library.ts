// 工作台 · 示例世界与模板库：8 套可直接开演的完整示例世界 + 8 个一句话题材模板。
// 示例世界从静态资源按需载入，用现有接口落成世界书、角色卡、群像与开场白，不调用模型。
import { errorMessage, escapeAttr, escapeHtml, getJSON, html, postJSON, putJSON, toast } from "./api.ts";
import { EVENTS } from "../events.ts";
import { state } from "./state.ts";
import { closeModal, openModal } from "./modal.ts";
import { loadCharacters } from "./characters.ts";
import { loadSceneCatalog, openScene } from "./scenes.ts";
import { bindActorToWorld } from "./world-package.ts";

export interface StarterTemplate {
  id: string;
  title: string;
  tag: string;
  desc: string;
  hook: string;
  cast: string;
  brief: string;
  quick?: boolean;
}

export const STARTER_TEMPLATES: StarterTemplate[] = [
  {
    id: "snow",
    title: "雪原旅店",
    tag: "悬疑群像 · 封闭空间",
    desc: "暴风雪封路，三个各怀秘密的旅客被困在同一间旅店。",
    hook: "第一幕：一封无人认领的信出现在前台。",
    cast: "3 位角色 · 各怀秘密",
    brief: "雪原旅店，暴风雪封路，三个各怀秘密的人被困在同一间旅店；第一幕从一封无人认领的信开始，悬疑群像。",
    quick: true,
  },
  {
    id: "rain",
    title: "雨夜书店",
    tag: "都市奇谈 · 命运相遇",
    desc: "旧城区一家只在雨夜营业的书店，三位客人被一本会改写结局的日记牵到一起。",
    hook: "第一幕：午夜后有人推门进来，带来一本写着他们名字的日记。",
    cast: "3 位角色 · 互不相识",
    brief: "雨夜书店，旧城区一家只在雨夜营业的书店，三个互不相识的客人因一本会改写结局的日记相遇；第一幕从午夜后有人推门进来开始，都市奇谈。",
    quick: true,
  },
  {
    id: "train",
    title: "午夜列车",
    tag: "奇幻冒险 · 旅途困局",
    desc: "一列穿行在北境雪原的夜车，三位乘客被困在同一节车厢。",
    hook: "第一幕：广播突然报出一个不存在的站名。",
    cast: "3 位角色 · 无处下车",
    brief: "午夜列车，一列穿行在北境雪原的夜车上，列车长、占卜师、逃婚的贵族小姐被困在同一节车厢；第一幕从广播突然报出一个不存在的站名开始，奇幻冒险。",
    quick: true,
  },
  {
    id: "academy",
    title: "雾港学院",
    tag: "校园悬疑 · 被抹去的一届",
    desc: "海雾包围的寄宿学院里，三个新生发现校史抹去了整整一届学生。",
    hook: "第一幕：他们在旧钟楼里找到一封写给自己的信。",
    cast: "3 位新生 · 旧钟楼",
    brief: "雾港学院，一座被海雾包围的寄宿学院，三个新生发现校史里抹去了整整一届学生；第一幕从他们在旧钟楼里找到一封写给自己的信开始，校园奇幻悬疑。",
    quick: true,
  },
  {
    id: "lighthouse",
    title: "深海灯塔",
    tag: "海雾惊悚 · 孤岛守望",
    desc: "退休守夜人、失踪的补给船，以及每晚多出一盏不该亮的海上灯火。",
    hook: "第一幕：潮水把一只写着明天日期的漂流瓶推上礁石。",
    cast: "3 位角色 · 孤岛困局",
    brief: "深海灯塔，一座建在礁石上的旧灯塔，退休守夜人、来查失踪补给船的调查员和突然出现的陌生人被困在涨潮的夜里；第一幕从海上多出一盏不该亮的灯火开始，海雾惊悚。",
  },
  {
    id: "changan",
    title: "长安夜市",
    tag: "古风探案 · 上元灯会",
    desc: "上元夜的长安西市，一盏走马灯里藏着失踪画师的最后一幅画。",
    hook: "第一幕：灯影里出现了不该在场的第四个人。",
    cast: "3 位角色 · 一夜破案",
    brief: "长安夜市，上元灯会当夜的长安西市，卖灯少女、金吾卫校尉和西域画师被一桩失踪案缠住；第一幕从一盏走马灯里出现不该在场的第四道影子开始，古风探案。",
  },
  {
    id: "station",
    title: "星际驿站",
    tag: "太空歌剧 · 边界补给站",
    desc: "银河边境的补给站，最后一批难民船和追捕舰同时抵达。",
    hook: "第一幕：气闸倒计时开始，站里只剩一个泊位。",
    cast: "3 位角色 · 两难抉择",
    brief: "星际驿站，银河边境一座只有三人的补给站，最后一批难民船和追捕舰同时请求停靠；第一幕从气闸倒计时只剩十分钟、站里只有一个泊位开始，太空歌剧。",
  },
  {
    id: "troupe",
    title: "旧城戏班",
    tag: "年代群像 · 一座戏台",
    desc: "乱世里快要散班的戏班，收到一封要求匿名包场的帖子。",
    hook: "第一幕：开锣前，班主发现戏箱里多了一件带血的戏服。",
    cast: "3 位角色 · 戏班去留",
    brief: "旧城戏班，民国乱世里一座快要散班的戏班子，班主、台柱和新来的琴师被一封匿名包场帖难住；第一幕从开锣前戏箱里多出一件带血的戏服开始，年代群像。",
  },
];

interface StarterPackMeta {
  order: number;
  slug: string;
  title: string;
  genre: string;
  one_liner: string;
  player_fantasy?: string;
  tone?: string;
  scene: { name?: string; place?: string; time?: string; hook?: string };
  cast: Array<{ name: string; tagline?: string }>;
  entry_count: number;
  character_count: number;
  file: string;
}

interface PackWorldEntry {
  comment?: string;
  keys?: string[];
  constant?: boolean;
  content?: string;
  probability?: number;
  useProbability?: boolean;
}

interface PackCharacter {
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

interface PackScene {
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

interface StarterPack {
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

let metaCache: StarterPackMeta[] | null = null;
let activeTab: "worlds" | "templates" = "worlds";
let currentMeta: StarterPackMeta[] = [];
let loadingSlug = "";

async function loadStarterMeta(): Promise<StarterPackMeta[]> {
  if (metaCache) return metaCache;
  const data = await getJSON<StarterPackMeta[]>("assets/starter-packs/index.json");
  metaCache = Array.isArray(data) ? data : [];
  return metaCache;
}

function installedGroup(slug: string) {
  return (state.groups || []).find((group) => {
    const meta = (group.metadata || {}) as { starter_pack?: boolean; pack_slug?: string };
    return meta.starter_pack === true && meta.pack_slug === slug;
  });
}

function worldCardsHtml(metas: StarterPackMeta[]): string {
  if (!metas.length) return '<div class="empty-state small"><span>示例世界资源还没准备好，请稍后再试。</span></div>';
  return metas.map((meta) => {
    const installed = installedGroup(meta.slug);
    const loading = loadingSlug === meta.slug;
    const cast = meta.cast.map((item) => item.name).join(" · ");
    const action = installed ? "enter" : "import";
    const label = loading ? "正在搭建世界…" : installed ? "进入示例" : "载入示例世界";
    return `<article class="starter-world-card${installed ? " is-installed" : ""}">
      <div class="starter-card-head">
        <span class="starter-card-no">${String(meta.order).padStart(2, "0")}</span>
        <span class="starter-card-tag">${escapeHtml(meta.genre)}</span>
      </div>
      <h3>${escapeHtml(meta.title)}</h3>
      <p class="starter-card-desc">${escapeHtml(meta.one_liner)}</p>
      <p class="starter-card-hook"><span>开场</span>${escapeHtml(meta.scene.hook || "")}</p>
      <div class="starter-card-cast"><span>${escapeHtml(cast)}</span><small>${meta.entry_count} 条世界书 · ${meta.character_count} 位角色 · 开荒剧团</small></div>
      <div class="starter-card-foot">
        <button type="button" class="ghost-btn starter-card-btn" data-starter-${action}="${escapeAttr(meta.slug)}" ${loading ? "disabled" : ""}>${label}</button>
        <span class="starter-card-state">${installed ? "已在本机" : "免生成 · 一键可演"}</span>
      </div>
    </article>`;
  }).join("");
}

function templateCardsHtml(): string {
  return STARTER_TEMPLATES.map((template, index) => `<article class="starter-template-card">
    <div class="starter-card-head">
      <span class="starter-card-no">${String(index + 1).padStart(2, "0")}</span>
      <span class="starter-card-tag">${escapeHtml(template.tag)}</span>
    </div>
    <h3>${escapeHtml(template.title)}</h3>
    <p class="starter-card-desc">${escapeHtml(template.desc)}</p>
    <p class="starter-card-hook"><span>钩子</span>${escapeHtml(template.hook)}</p>
    <div class="starter-card-foot">
      <span class="starter-card-state">${escapeHtml(template.cast)}</span>
      <button type="button" class="ghost-btn starter-card-btn" data-template-pick="${escapeAttr(template.id)}">套用模板</button>
    </div>
  </article>`).join("");
}

function paintLibraryBody(): void {
  const body = document.querySelector<HTMLElement>("#starterLibraryBody");
  if (!body) return;
  body.innerHTML = activeTab === "worlds" ? worldCardsHtml(currentMeta) : templateCardsHtml();
  document.querySelectorAll<HTMLElement>("[data-library-tab]").forEach((tab) => {
    const on = tab.dataset.libraryTab === activeTab;
    tab.classList.toggle("on", on);
    tab.setAttribute("aria-selected", String(on));
  });
}

function packTone(pack: StarterPack): string {
  const tone = pack.tone as unknown;
  if (Array.isArray(tone)) return tone.map((item) => String(item)).filter(Boolean).join("、");
  return String(tone || "");
}

function buildWorldBook(pack: StarterPack): Record<string, unknown> {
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

function uniqueWorldName(base: string): string {
  const existing = (state.worlds || []).map((item: { name?: string }) => String(item.name || ""));
  const clean = base.trim() || "示例世界";
  if (!existing.includes(clean)) return clean;
  let index = 2;
  while (existing.includes(`${clean}-${index}`)) index += 1;
  return `${clean}-${index}`;
}

function uniqueCharacterName(base: string, used: Set<string>): string {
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

function buildCharacterCard(pack: StarterPack, character: PackCharacter, savedName: string): Record<string, unknown> {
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

function roleNames(scene: PackScene): string {
  return (scene.player_roles || [])
    .map((role) => (typeof role === "string" ? role : role?.name || ""))
    .map((name) => name.trim())
    .filter(Boolean)
    .join(" / ");
}

function buildScenario(pack: StarterPack): string {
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

async function installStarterPack(meta: StarterPackMeta, button: HTMLButtonElement): Promise<void> {
  if (loadingSlug) return;
  loadingSlug = meta.slug;
  button.disabled = true;
  button.textContent = "正在搭建世界…";
  try {
    const pack = await getJSON<StarterPack>(`assets/starter-packs/${meta.file}`);
    if (!pack?.world?.entries?.length || !pack?.characters?.length) throw new Error("示例世界资源不完整");

    const targetWorld = uniqueWorldName(pack.world.name || meta.title);
    const createdWorld = await postJSON<{ name?: string }>(`api/worlds/${encodeURIComponent(targetWorld)}`, buildWorldBook(pack));
    const worldName = String(createdWorld?.name || targetWorld);

    const usedNames = new Set((state.characters || []).map((card) => String(card.name || "")));
    const savedCharacters: Array<{ id: string; name: string; originalName: string }> = [];
    for (const character of pack.characters) {
      const savedName = uniqueCharacterName(character.name, usedNames);
      const saved = await postJSON<{ id?: string; name?: string }>("api/characters", buildCharacterCard(pack, character, savedName));
      if (!saved?.id) throw new Error(`角色「${character.name}」没能写入`);
      const finalName = String(saved.name || savedName);
      usedNames.add(finalName);
      savedCharacters.push({ id: saved.id, name: finalName, originalName: character.name });
      await bindActorToWorld(saved.id, finalName, worldName, `示例 · ${pack.title}`);
    }

    const speaker = savedCharacters.find((item) => item.originalName === pack.scene.opening_speaker) || savedCharacters[0];
    if (!speaker) throw new Error("示例世界没有可开场的角色");
    const memberIds = [speaker.id, ...savedCharacters.filter((item) => item.id !== speaker.id).map((item) => item.id)];
    const memberConfig: Record<string, { weight: number; cooldown: number }> = {};
    for (const id of memberIds) {
      memberConfig[id] = { weight: id === speaker.id ? 3 : 2, cooldown: id === speaker.id ? 0 : 1 };
    }
    const scene = pack.scene || {};
    const groupBody = {
      id: "",
      name: String(pack.title || meta.title).replace("：", "·开荒："),
      members: memberIds,
      avatar: null,
      speaker_strategy: "smart",
      member_config: memberConfig,
      disabled_members: [],
      allow_self_responses: false,
      auto_mode_delay_ms: 0,
      generation_mode: "append",
      generation_mode_join_prefix: "{{char}}：",
      generation_mode_join_suffix: "（END）",
      fav: true,
      hide_muted_sprites: true,
      chat_id: null,
      chats: [],
      world_id: worldName,
      scene_name: scene.name || "",
      scenario: buildScenario(pack),
      scene_profile: {
        place: scene.place || "",
        time: scene.time || "",
        mood: packTone(pack),
        summary: scene.weather || "",
        goal: scene.pressure || "",
        entry: scene.hook || "",
        danger: (scene.complications || []).slice(0, 2).join("；"),
      },
      metadata: {
        starter_pack: true,
        pack_slug: pack.slug,
        genre: pack.genre || "",
        one_liner: pack.one_liner || "",
        order: Number(pack.order || meta.order || 0),
        stage: "开荒",
      },
    };
    const group = await postJSON<Record<string, unknown> & { id?: string }>("api/groups", groupBody);
    if (!group?.id) throw new Error("示例剧团没能创建");
    if (scene.opening) {
      await postJSON(`api/groups/${encodeURIComponent(group.id)}/chats`, {
        chat_id: "default",
        greeting: scene.opening,
        speaker_id: speaker.id,
      });
      await putJSON(`api/groups/${encodeURIComponent(group.id)}`, {
        ...group,
        chat_id: "default",
        chats: ["default"],
      });
    }

    await loadCharacters(false);
    await loadSceneCatalog();
    closeModal(true);
    await openScene(`group:${group.id}`);
    toast(`已载入示例世界：${pack.title}（3 位角色 · 开荒剧团）`);
  } catch (err: unknown) {
    button.disabled = false;
    button.textContent = "载入示例世界";
    toast(`载入示例失败：${errorMessage(err)}`, true);
  } finally {
    loadingSlug = "";
  }
}

function applyTemplate(template: StarterTemplate): void {
  closeModal(true);
  document.dispatchEvent(new CustomEvent(EVENTS.openCreator, { detail: { kind: "ensemble", fromAgent: true } }));
  window.setTimeout(() => {
    const brief = document.querySelector<HTMLTextAreaElement>("#creatorBrief");
    if (!brief) return;
    brief.value = template.brief;
    brief.dispatchEvent(new Event("input", { bubbles: true }));
    brief.focus();
    const hint = document.querySelector<HTMLElement>("#creatorHint");
    if (hint) hint.textContent = `已套用模板：${template.title} · 可修改后再生成`;
  }, 90);
  toast(`已套用模板：${template.title}`);
}

function renderShell(): string {
  return `<div class="starter-library">
    <div class="starter-library-lead">先挑一个现成的世界直接开演，或选一个题材模板让设定师现写。示例世界会落成世界书、角色卡、开荒剧团与开场白；素材都在本机，不经过云端，也不消耗模型额度。</div>
    <div class="starter-library-tabs" role="tablist" aria-label="示例世界与模板库">
      <button type="button" role="tab" data-library-tab="worlds" class="on" aria-selected="true"><b>示例世界</b><small>8 套完整开局 · 免生成直接演</small></button>
      <button type="button" role="tab" data-library-tab="templates" aria-selected="false"><b>题材模板</b><small>8 个一句话题材 · 让设定师现写</small></button>
    </div>
    <div id="starterLibraryBody" class="starter-library-body" role="tabpanel"><div class="starter-library-loading">正在整理示例世界…</div></div>
  </div>`;
}

export function openStarterLibrary(tab: "worlds" | "templates" = "worlds"): void {
  activeTab = tab;
  let ready = false;
  openModal({
    title: "示例世界与模板库",
    wide: true,
    confirmText: "关闭",
    body: renderShell(),
    onConfirm: () => closeModal(),
    onOpen: () => {
      const root = document.querySelector<HTMLElement>(".starter-library");
      if (!root) return;
      root.addEventListener("click", (event: MouseEvent) => {
        const target = event.target instanceof Element ? event.target : null;
        if (!target) return;
        const tabButton = target.closest<HTMLElement>("[data-library-tab]");
        if (tabButton) {
          activeTab = tabButton.dataset.libraryTab === "templates" ? "templates" : "worlds";
          paintLibraryBody();
          return;
        }
        const templateButton = target.closest<HTMLElement>("[data-template-pick]");
        if (templateButton) {
          const template = STARTER_TEMPLATES.find((item) => item.id === templateButton.dataset.templatePick);
          if (template) applyTemplate(template);
          return;
        }
        const enterButton = target.closest<HTMLElement>("[data-starter-enter]");
        if (enterButton) {
          const group = installedGroup(enterButton.dataset.starterEnter || "");
          if (group) {
            closeModal(true);
            void openScene(`group:${group.id}`).then(() => toast("已进入示例世界"));
          }
          return;
        }
        const importButton = target.closest<HTMLElement>("[data-starter-import]");
        if (importButton && importButton instanceof HTMLButtonElement) {
          const meta = currentMeta.find((item) => item.slug === importButton.dataset.starterImport);
          if (meta) void installStarterPack(meta, importButton);
        }
      });
      loadStarterMeta()
        .then((metas) => {
          currentMeta = metas;
          ready = true;
          paintLibraryBody();
        })
        .catch((err: unknown) => {
          console.warn("示例世界目录读取失败", err);
          const body = document.querySelector<HTMLElement>("#starterLibraryBody");
          if (body) body.innerHTML = html`<div class="empty-state small"><span>示例世界目录读取失败；仍可切到「题材模板」让设定师现写。</span></div>`;
          if (!ready && activeTab === "worlds") {
            const tab = document.querySelector<HTMLElement>('[data-library-tab="templates"]');
            if (tab) {
              activeTab = "templates";
              tab.click();
            }
          }
        });
    },
  });
}