// 工作台 · 驻团设定师：把各类草稿摊平成界面字段，并做落库前自检。
//
// 都是纯函数：入参草稿，出参字符串或结构，不读写模块状态。

import { escapeHtml } from "./api.ts";
import type {
  CreatorAct,
  CreatorBeat,
  CreatorCardData,
  CreatorCharacter,
  CreatorDraft,
  CreatorEntry,
  CreatorReviewIssue,
  CreatorScene,
} from "./creator-types.ts";

export function row(label: string, value: unknown, clamp = "") {
  if (!value) return "";
  const text = Array.isArray(value) ? value.join(" · ") : String(value);
  return `<div class="draft-row"><span class="draft-key">${escapeHtml(label)}</span><span class="draft-val ${clamp}">${escapeHtml(text)}</span></div>`;
}

export function characterFields(draft: CreatorDraft) {
  return [
    row("名字", draft.name),
    row("一句话", draft.tagline),
    row("描述", draft.description, "clamp"),
    row("性格", draft.personality, "clamp"),
    row("场景", draft.scenario, "clamp"),
    row("开场白", draft.first_mes, "clamp"),
    row("示例", draft.mes_example, "clamp"),
    row("标签", draft.tags),
    row("头像", draft.avatar_prompt, "clamp"),
  ].join("");
}

export function entryKeys(entry: CreatorEntry) {
  const raw = entry?.keys ?? entry?.key ?? [];
  if (Array.isArray(raw)) return raw.map((key) => String(key).trim()).filter(Boolean);
  return String(raw)
    .split(/[,，、]/)
    .map((key) => key.trim())
    .filter(Boolean);
}

export function beatText(beat: CreatorBeat | string | null | undefined) {
  if (typeof beat === "string") return beat;
  if (beat && typeof beat === "object") return beat.text || beat.summary || beat.action || "";
  return String(beat ?? "");
}

export function worldFields(draft: CreatorDraft) {
  const entries = Array.isArray(draft.entries) ? draft.entries : [];
  if (!entries.length) return `<div class="draft-raw">这版没有条目，换一版或手动补。</div>`;
  return entries
    .map(
      (entry, index) => `<div class="draft-row"><span class="draft-key">条目 ${index + 1}</span><span class="draft-val">
        <b>${escapeHtml(entryKeys(entry).join(" / ") || "无触发词")}</b><br>
        ${escapeHtml(entry.content || "")}
      </span></div>`,
    )
    .join("");
}

export function plotFields(draft: CreatorDraft) {
  const beats = Array.isArray(draft.beats) ? draft.beats : [];
  const scene = String(draft.scene || "").trim();
  const sceneRow = scene
    ? `<div class="draft-row"><span class="draft-key">场景</span><span class="draft-val">${escapeHtml(scene)}</span></div>`
    : "";
  if (!beats.length) return `${sceneRow}<div class="draft-raw">这版没有节拍，换一版或手动补。</div>`;
  return (
    sceneRow +
    beats
      .map(
        (beat, index) =>
          `<div class="draft-row"><span class="draft-key">${index + 1} · ${escapeHtml(beat.kind || "beat")}</span><span class="draft-val">${escapeHtml(beat.text || "")}${beat.branch ? `<br><span class="ghost-link">分支：${escapeHtml(beat.branch)}</span>` : ""}</span></div>`,
      )
      .join("")
  );
}

export function worldEntries(draft: CreatorDraft): CreatorEntry[] {
  const raw = draft?.world?.entries ?? draft?.entries;
  if (Array.isArray(raw)) return raw.filter(Boolean);
  if (raw && typeof raw === "object") return Object.values(raw).filter(Boolean) as CreatorEntry[];
  return [];
}

export function ensembleCharacters(draft: CreatorDraft): CreatorCharacter[] {
  return Array.isArray(draft?.characters) ? draft.characters.filter((item) => item && typeof item === "object") : [];
}

export function ensembleOpening(draft: CreatorDraft) {
  const opening = draft?.opening;
  return opening && typeof opening === "object" ? opening : {};
}

export function ensembleCharacter(draft: CreatorCharacter, index: number) {
  const tags = Array.isArray(draft.tags) ? draft.tags : draft.tags ? [draft.tags] : [];
  const description = String(draft.description || "").trim();
  const personality = String(draft.personality || "").trim();
  const scenario = String(draft.scenario || "").trim();
  const firstMes = String(draft.first_mes || "").trim();
  const role = String(draft.role || "").trim();
  const voice = String(draft.voice || "").trim();
  const knows = Array.isArray(draft.knows) ? draft.knows.filter(Boolean).slice(0, 3) : [];
  const unknown = Array.isArray(draft.unknown) ? draft.unknown.filter(Boolean).slice(0, 3) : [];
  const roleLabel = { protagonist: "主角", antagonist: "反派", support: "配角", npc: "NPC" }[role] || role;
  return `<article class="ensemble-char">
    <div class="ensemble-char-head"><span class="ensemble-num">${String(index + 1).padStart(2, "0")}</span><b>${escapeHtml(draft.name || "未命名")}</b><span>${escapeHtml(draft.tagline || "")}</span></div>
    ${roleLabel || draft.playable ? `<div class="ensemble-char-line"><span class="ensemble-label">定位</span><span>${escapeHtml([roleLabel, draft.playable ? "可扮演" : ""].filter(Boolean).join(" · "))}</span></div>` : ""}
    <p><span class="ensemble-label">身份</span>${escapeHtml(description || "身份与处境未写")}</p>
    <div class="ensemble-char-line"><span class="ensemble-label">性格</span><span>${escapeHtml(personality || "性格未写")}</span></div>
    ${voice ? `<div class="ensemble-char-line"><span class="ensemble-label">语感</span><span>${escapeHtml(voice)}</span></div>` : ""}
    ${scenario ? `<div class="ensemble-char-line"><span class="ensemble-label">入场</span><span>${escapeHtml(scenario)}</span></div>` : ""}
    ${firstMes ? `<div class="ensemble-char-line ensemble-char-voice"><span class="ensemble-label">开口</span><span>${escapeHtml(firstMes)}</span></div>` : ""}
    ${knows.length ? `<div class="ensemble-char-line"><span class="ensemble-label">知道</span><span>${escapeHtml(knows.join("；"))}</span></div>` : ""}
    ${unknown.length ? `<div class="ensemble-char-line"><span class="ensemble-label">不知道</span><span>${escapeHtml(unknown.join("；"))}</span></div>` : ""}
    <div class="ensemble-char-foot"><span>标签</span><span>${escapeHtml(tags.slice(0, 2).join(" / ") || "无标签")}</span></div>
  </article>`;
}

export function ensembleFields(draft: CreatorDraft) {
  const entries = worldEntries(draft);
  const characters = ensembleCharacters(draft);
  const opening = ensembleOpening(draft);
  const book = draft?.world?.book_name || "未命名世界";
  const world = draft?.world || {};
  const genreText = Array.isArray(world.genre)
    ? world.genre.map((item) => String(item ?? "").trim()).filter(Boolean).join(" / ")
    : String(world.genre || "").trim();
  const worldMeta = [genreText, String(world.era || "").trim(), String(world.tone || "").trim()].filter(Boolean).join(" · ");
  const worldSummary = String(world.summary || "").trim();
  const worldCustom = (Array.isArray(world.custom_fields) ? world.custom_fields : [])
    .map((item) => ({
      key: String(item?.key ?? "").trim(),
      value: String(item?.value ?? "").trim(),
    }))
    .filter((item) => item.key || item.value)
    .map((item) => (item.key && item.value ? `${item.key}：${item.value}` : item.key || item.value));
  const beats = Array.isArray(opening.beats) ? opening.beats : [];
  const worldNotes = entries.length
    ? entries
        .slice(0, 3)
        .map(
          (entry) => `<div class="ensemble-world-note">
            <span class="ensemble-world-keys">${entryKeys(entry).map((key) => `<i>${escapeHtml(key)}</i>`).join("") || "<i>无关键词</i>"}</span>
            <p>${escapeHtml(String(entry.content || "").trim() || "条目正文未写")}</p>
          </div>`,
        )
        .join("")
    : '<div class="draft-raw">这版还没有世界书条目，换一版。</div>';
  return `<div class="ensemble-preview">
    <div class="ensemble-world">
      <div class="ensemble-kicker">世界观 · 一页纸</div>
      <b>${escapeHtml(book)}</b>
      ${worldMeta ? `<span>${escapeHtml(worldMeta)}</span>` : ""}
      ${worldSummary ? `<span>${escapeHtml(worldSummary)}</span>` : ""}
      ${worldCustom.length ? `<span>本世界设定：${escapeHtml(worldCustom.join("；"))}</span>` : ""}
      <span>${entries.length} 条世界规则 · ${characters.length} 位角色</span>
      <div class="ensemble-world-notes">${worldNotes}</div>
      ${entries.length > 3 ? `<span class="ensemble-more">还有 ${entries.length - 3} 条，采用后全部写入世界书</span>` : ""}
    </div>
    <div class="ensemble-section-head">角色 · 三张卡</div>
    <div class="ensemble-cast">${characters.map((item, index) => ensembleCharacter(item, index)).join("") || '<div class="draft-raw">这版没有角色，换一版。</div>'}</div>
    <div class="ensemble-opening">
      <div class="ensemble-kicker">第一幕 · ${escapeHtml(opening.speaker || "待定")}</div>
      <b>${escapeHtml(opening.summary || "还没有开场")}</b>
      <p><span class="ensemble-label">时间地点</span>${escapeHtml(opening.scene || "未写")}</p>
      <div class="ensemble-opening-text">${escapeHtml(opening.text || "")}</div>
      ${beats.length ? `<div class="ensemble-section-sub">可演方向</div><ol>${beats.map((beat) => `<li>${escapeHtml(beatText(beat))}</li>`).join("")}</ol>` : ""}
    </div>
  </div>`;
}

export function novelEntries(draft: CreatorDraft): CreatorEntry[] {
  return Array.isArray(draft?.world?.entries) ? draft.world.entries.filter(Boolean) : [];
}

export function novelOutline(draft: CreatorDraft): CreatorAct[] {
  return Array.isArray(draft?.outline) ? draft.outline.filter(Boolean) : [];
}

export function novelScenes(draft: CreatorDraft): CreatorScene[] {
  return Array.isArray(draft?.scenes) ? draft.scenes.filter(Boolean) : [];
}

export function novelGraphCharacters(draft: CreatorDraft): CreatorCharacter[] {
  const characters = draft?.character_graph?.characters;
  return Array.isArray(characters) ? characters.filter((item) => item && typeof item === "object") : [];
}

export function novelReview(draft: CreatorDraft): CreatorReviewIssue[] {
  return Array.isArray(draft?.review) ? draft.review.filter((item) => item && typeof item === "object") : [];
}

export function novelIssueKey(issue: CreatorReviewIssue) {
  return [issue.target_type, issue.target_id, issue.field, String(issue.detail || "").trim()]
    .map((value) => String(value || "").trim())
    .join("|");
}

export function novelReviewStatePayload(ignoredKeys: string[] = [], acceptedKeys: string[] = []) {
  const state: Record<string, string> = {};
  for (const key of Array.isArray(acceptedKeys) ? acceptedKeys : []) {
    if (key) state[String(key)] = "accepted";
  }
  for (const key of Array.isArray(ignoredKeys) ? ignoredKeys : []) {
    if (key) state[String(key)] = "ignored";
  }
  return state;
}

export function novelGraphFields(draft: CreatorDraft) {
  const characters = novelGraphCharacters(draft);
  const unresolved = Array.isArray(draft?.character_graph?.unresolved)
    ? draft.character_graph.unresolved.filter(Boolean)
    : [];
  if (!characters.length && !unresolved.length) return "";
  const tierLabel: Record<string, string> = { core: "核心", support: "配角", minor: "功能" };
  const rows = characters
    .map((item) => {
      const name = String(item.name || "未命名").trim();
      const tier = tierLabel[String(item.tier || "")] || "角色";
      const identity = String(item.identity || "").trim();
      const aliases = Array.isArray(item.aliases) ? item.aliases.filter(Boolean) : [];
      const evidence = String(item.evidence || "").trim();
      return `<div class="novel-graph-row">
        <div class="novel-graph-name"><b>${escapeHtml(name)}</b><span>${escapeHtml(tier)}${identity ? ` · ${escapeHtml(identity)}` : ""}</span></div>
        ${aliases.length ? `<p>别名：${escapeHtml(aliases.join("、"))}</p>` : ""}
        ${evidence ? `<i>依据：${escapeHtml(evidence)}</i>` : ""}
      </div>`;
    })
    .join("");
  return `<div class="novel-section-head">角色图谱<span>${characters.length} 人 · 已归并别名</span></div>
    <div class="novel-graph">${rows || '<div class="draft-raw">这版没有角色图谱。</div>'}
      ${unresolved.length ? `<div class="creator-note">未确认：${escapeHtml(unresolved.join("、"))}</div>` : ""}
    </div>`;
}

export function novelReviewFields(draft: CreatorDraft, id = 0, ignoredKeys: string[] = [], acceptedKeys: string[] = []) {
  const review = novelReview(draft);
  if (!review.length) return "";
  const ignoredSet = new Set(Array.isArray(ignoredKeys) ? ignoredKeys : []);
  const acceptedSet = new Set(Array.isArray(acceptedKeys) ? acceptedKeys : []);
  const pendingCount = review.filter((issue) => {
    const key = novelIssueKey(issue);
    return !ignoredSet.has(key) && !acceptedSet.has(key);
  }).length;
  const kindLabel: Record<string, string> = {
    missing_character: "漏角色",
    wrong_identity: "认错人",
    unsupported_detail: "无依据细节",
    missing_scene: "漏场景",
    contradiction: "前后矛盾",
    worldbook_gap: "世界书缺口",
  };
  return `<div class="novel-section-head">审稿<span>${review.length} 处 · 待确认 ${pendingCount} · 已接受 ${acceptedSet.size} · 已忽略 ${ignoredSet.size} · 接受/忽略都会单独保存</span></div>
    <div class="novel-review">${review
      .map((issue, index) => {
        const severity = ["high", "medium", "low"].includes(String(issue.severity || "")) ? String(issue.severity) : "low";
        const kind = kindLabel[String(issue.kind || "")] || "待确认";
        const evidence = String(issue.evidence || "").trim();
        const fix = String(issue.fix || "").trim();
        const target = [issue.target_type, issue.target_id, issue.field]
          .filter(Boolean)
          .join(" / ");
        const key = novelIssueKey(issue);
        const ignored = ignoredSet.has(key);
        const accepted = !ignored && acceptedSet.has(key);
        const locked = ignored || accepted;
        const status = ignored ? " · 已忽略" : accepted ? " · 已接受" : "";
        return `<div class="novel-review-item is-${severity}${ignored ? " is-ignored" : ""}${accepted ? " is-accepted" : ""}">
          <div class="novel-review-tools">
            <label class="novel-review-pick"><input type="checkbox" data-review-pick="${id}" data-review-index="${index}" ${locked ? "disabled" : "checked"}><span>修这条${status}</span></label>
            <span class="novel-review-actions">
              <button class="novel-review-accept" type="button" data-review-accept="${id}" data-review-key="${escapeHtml(key)}">${accepted ? "取消接受" : "接受"}</button>
              <button class="novel-review-ignore" type="button" data-review-ignore="${id}" data-review-key="${escapeHtml(key)}">${ignored ? "恢复" : "忽略"}</button>
            </span>
          </div>
          <div><b>${escapeHtml(kind)}</b><span>${escapeHtml(String(issue.detail || ""))}</span></div>
          ${target ? `<p>定位：${escapeHtml(target)}</p>` : ""}
          ${evidence ? `<p>依据：${escapeHtml(evidence)}</p>` : ""}
          ${fix ? `<p>建议：${escapeHtml(fix)}</p>` : ""}
        </div>`;
      })
      .join("")}</div>`;
}

export function novelMeta(draft: CreatorDraft) {
  return draft?.meta && typeof draft.meta === "object" ? draft.meta : {};
}

export function novelStart(draft: CreatorDraft) {
  return draft?.start && typeof draft.start === "object" ? draft.start : {};
}

export function novelKindLabel(kind: unknown) {
  return {
    era: "时代",
    place: "地点",
    faction: "势力",
    society: "社会",
    rule: "规则",
    item: "物品",
    history: "历史",
    conflict: "冲突",
    hook: "钩子",
    term: "术语",
  }[String(kind || "")] || "设定";
}

export function novelHealthFields(draft: CreatorDraft) {
  const meta = novelMeta(draft);
  const entries = novelEntries(draft);
  const outline = novelOutline(draft);
  const characters = ensembleCharacters(draft);
  const scenes = novelScenes(draft);
  const review = novelReview(draft);
  const count = (key: string, fallback: number) => {
    const value = Number(meta[key]);
    return Number.isFinite(value) && value >= 0 ? value : fallback;
  };
  const sourceChars = count("source_chars", 0);
  const coverage = meta.coverage === "single_chapter" ? "单章精读" : String(meta.coverage || "单章精读");
  const warnings = Array.isArray(meta.worldbook_warnings) ? meta.worldbook_warnings.filter(Boolean) : [];
  const rows = [
    ["故事单元", count("unit_count", outline.length)],
    ["世界书", count("world_entry_count", entries.length)],
    ["角色", count("character_count", characters.length)],
    ["场景", count("scene_count", scenes.length)],
    ["待确认", count("review_count", review.length)],
    ["导入问题", count("issue_count", Array.isArray(draft?.issues) ? draft.issues.length : 0)],
  ];
  return `<div class="novel-health">
    <div class="novel-health-head"><b>导入体检</b><span>${escapeHtml(coverage)}${sourceChars ? ` · 原文 ${sourceChars} 字` : ""}${meta.max_chapter_chars ? ` · 上限 ${meta.max_chapter_chars} 字` : ""}</span></div>
    <div class="novel-health-grid">${rows.map(([label, value]) => `<div><b>${escapeHtml(String(value))}</b><span>${escapeHtml(label)}</span></div>`).join("")}</div>
    ${warnings.length ? `<div class="novel-health-warn">世界书建议：${warnings.map((item) => escapeHtml(item)).join("；")}</div>` : ""}
  </div>`;
}

export function novelEntryCard(entry: CreatorEntry) {
  const keys = entryKeys(entry);
  const secondary = Array.isArray(entry.secondary_keys) ? entry.secondary_keys.filter(Boolean) : [];
  const kind = novelKindLabel(entry.kind);
  const constant = entry.constant === true;
  const priority = Number(entry.priority);
  const evidence = String(entry.evidence || "").trim();
  return `<div class="novel-entry${constant ? " is-constant" : ""}">
    <div class="novel-entry-head"><b>${escapeHtml(String(entry.comment || kind || "未命名设定"))}</b><span class="novel-badge">${escapeHtml(kind)}</span>${constant ? '<span class="novel-badge is-constant">常驻</span>' : ""}${Number.isFinite(priority) ? `<span class="novel-badge is-priority">优先级 ${escapeHtml(String(priority))}</span>` : ""}</div>
    <div class="novel-entry-keys">${keys.map((key) => `<i>${escapeHtml(key)}</i>`).join("") || "<i>无触发词</i>"}${secondary.length ? `<span>限定：${secondary.map((key) => escapeHtml(key)).join(" / ")}</span>` : ""}</div>
    <p>${escapeHtml(String(entry.content || "").trim() || "条目正文未写")}</p>
    ${evidence ? `<div class="novel-entry-evidence">依据：${escapeHtml(evidence)}</div>` : ""}
  </div>`;
}

export function novelStartFields(draft: CreatorDraft) {
  const start = novelStart(draft);
  if (!start.scene && !start.opening) return "";
  const roles = Array.isArray(start.player_roles) ? start.player_roles.filter(Boolean) : [];
  const defaultRole = roles.find((role) => role.id === start.default_role);
  const roleText = defaultRole ? `${defaultRole.label || defaultRole.id} · ${defaultRole.description || ""}` : String(start.default_role || "原主角");
  const actions = Array.isArray(start.suggested_actions) ? start.suggested_actions.filter(Boolean) : [];
  const knows = Array.isArray(start.player_knows) ? start.player_knows.filter(Boolean) : [];
  return `<div class="novel-section-head">开局包<span>直接可开演</span></div>
    <div class="novel-start">
      <div class="novel-start-row"><span>你演谁</span><b>${escapeHtml(roleText)}</b></div>
      <div class="novel-start-row"><span>从哪开始</span><b>${escapeHtml(String(start.scene || "未指定场景"))}</b></div>
      ${start.opening ? `<div class="novel-scene-opening">${escapeHtml(String(start.opening))}</div>` : ""}
      ${knows.length ? `<div class="novel-start-list"><span>开局已知</span><ul>${knows.map((item) => `<li>${escapeHtml(String(item))}</li>`).join("")}</ul></div>` : ""}
      ${actions.length ? `<div class="novel-start-list"><span>建议行动</span><ol>${actions.map((item) => `<li>${escapeHtml(String(item))}</li>`).join("")}</ol></div>` : ""}
    </div>`;
}

export function novelFields(draft: CreatorDraft, id = 0, ignoredKeys: string[] = [], acceptedKeys: string[] = []) {
  const title = String(draft?.title || "未命名小说");
  const logline = String(draft?.logline || "");
  const genre = Array.isArray(draft?.genre) ? draft.genre.filter(Boolean) : [];
  const entries = novelEntries(draft);
  const outline = novelOutline(draft);
  const characters = ensembleCharacters(draft);
  const scenes = novelScenes(draft);
  const entryHtml = entries.map((entry) => novelEntryCard(entry)).join("");
  const outlineHtml = outline
    .map((act, index) => {
      const beats = Array.isArray(act.beats) ? act.beats : [];
      const name = [act.act, act.title].filter(Boolean).join(" · ") || `第 ${index + 1} 幕`;
      return `<div class="novel-act"><b>${escapeHtml(name)}</b>
        <p>${escapeHtml(String(act.summary || ""))}</p>
        ${beats.length ? `<ol>${beats.map((beat) => `<li>${escapeHtml(beatText(beat))}</li>`).join("")}</ol>` : ""}
      </div>`;
    })
    .join("");
  const sceneHtml = scenes
    .map((scene) => {
      const cast = Array.isArray(scene.cast) ? scene.cast.filter(Boolean) : [];
      return `<div class="novel-scene${scene.starter ? " is-starter" : ""}">
        <div class="novel-scene-head"><b>${escapeHtml(scene.name || "未命名场景")}</b><span>${scene.mode === "group" ? "多人" : "单人"} · ${escapeHtml(cast.join("、") || "无 cast")}</span>${scene.starter ? '<span class="novel-badge is-starter">起始</span>' : ""}</div>
        <p>${escapeHtml([scene.place, scene.scene].filter(Boolean).join(" · ") || "地点未写")}</p>
        ${scene.goal ? `<p>目标：${escapeHtml(String(scene.goal))}</p>` : ""}
        ${scene.entry || scene.exit ? `<p class="novel-scene-flow">${escapeHtml([scene.entry ? `入场：${scene.entry}` : "", scene.exit ? `退场：${scene.exit}` : ""].filter(Boolean).join("　"))}</p>` : ""}
        ${scene.opening ? `<div class="novel-scene-opening">${escapeHtml(String(scene.opening))}</div>` : ""}
      </div>`;
    })
    .join("");
  const graphHtml = novelGraphFields(draft);
  const reviewHtml = novelReviewFields(draft, id, ignoredKeys, acceptedKeys);
  return `<div class="novel-preview">
    <div class="novel-hero">
      <div class="novel-kicker">小说改编 · 文本世界入口</div>
      <b>${escapeHtml(title)}</b>
      ${logline ? `<p>${escapeHtml(logline)}</p>` : ""}
      ${genre.length ? `<div class="novel-tags">${genre.map((tag) => `<i>${escapeHtml(tag)}</i>`).join("")}</div>` : ""}
      <p class="creator-note">导入只读这一章；世界书、角色、场景和开局包都能直接进项目。要换大纲或剧情，点下面的「按我的要求改」，只改副本，不覆盖原稿。</p>
    </div>
    ${novelHealthFields(draft)}
    <div class="novel-section-head">世界书<span>${entries.length} 条 · 分类型 / 可触发 / 有优先级</span></div>
    <div class="novel-entries">${entryHtml || '<div class="draft-raw">这版没有世界书条目。</div>'}</div>
    <div class="novel-section-head">大纲<span>${outline.length} 幕</span></div>
    <div class="novel-outline">${outlineHtml || '<div class="draft-raw">这版没有大纲。</div>'}</div>
    ${graphHtml}
    <div class="novel-section-head">角色<span>${characters.length} 张卡</span></div>
    <div class="novel-cast">${characters.map((item, index) => ensembleCharacter(item, index)).join("") || '<div class="draft-raw">这版没有角色。</div>'}</div>
    <div class="novel-section-head">场景<span>${scenes.length} 个入口</span></div>
    <div class="novel-scenes">${sceneHtml || '<div class="draft-raw">这版没有场景。</div>'}</div>
    ${novelStartFields(draft)}
    ${reviewHtml}
  </div>`;
}

export function checkNovel(draft: CreatorDraft) {
  const issues = [];
  const entries = novelEntries(draft);
  const outline = novelOutline(draft);
  const characters = ensembleCharacters(draft);
  const scenes = novelScenes(draft);
  const names = characters.map((item) => String(item.name || "").trim()).filter(Boolean);
  const genericKeys = new Set(["世界", "故事", "剧情", "人物", "设定", "这里", "他们", "主角", "场景", "东西"]);
  if (!String(draft?.title || "").trim()) issues.push("缺书名");
  if (!String(draft?.world?.book_name || "").trim()) issues.push("世界观缺书名");
  if (entries.length < 5) issues.push("世界书少于 5 条，文本世界容易只剩大纲");
  if (entries.length > 24) issues.push("世界书超过 24 条，先合并重复设定");
  let constantCount = 0;
  entries.forEach((entry, index) => {
    const content = String(entry?.content || "").trim();
    const keys = entryKeys(entry);
    const constant = entry?.constant === true;
    if (constant) constantCount += 1;
    if (content.length < 50) issues.push(`世界书第 ${index + 1} 条正文太短`);
    if (content.length > 320) issues.push(`世界书第 ${index + 1} 条超过 320 字，建议拆条`);
    if (!keys.length && !constant) issues.push(`世界书第 ${index + 1} 条没有触发词，也不是常驻`);
    if (keys.length && keys.every((key) => genericKeys.has(String(key).trim()))) issues.push(`世界书第 ${index + 1} 条只用了泛化触发词`);
  });
  if (constantCount > 3) issues.push(`世界书常驻条目 ${constantCount} 条，超过 3 条会挤占上下文`);
  if (outline.length < 2) issues.push("大纲少于 2 幕，主线立不住");
  outline.forEach((act, index) => {
    if (!String(act?.summary || "").trim()) issues.push(`大纲第 ${index + 1} 幕缺摘要`);
    if (!Array.isArray(act?.beats) || !act.beats.length) issues.push(`大纲第 ${index + 1} 幕缺节拍`);
  });
  if (characters.length < 1) issues.push("没有角色");
  if (new Set(names).size !== names.length) issues.push("角色名有重复");
  characters.forEach((item) => {
    if (!item.name) issues.push("有角色缺名字");
    for (const [field, label] of [
      ["tagline", "一句话身份"],
      ["description", "身份/处境"],
      ["personality", "性格"],
      ["scenario", "入场场景"],
      ["first_mes", "开场白"],
    ]) {
      if (!String(item[field] || "").trim()) issues.push(`${item.name || "某个角色"}缺${label}`);
    }
    issues.push(...characterFieldIssues(item));
  });
  if (scenes.length < 1) issues.push("没有可玩场景");
  const starters = scenes.filter((scene) => scene?.starter === true);
  if (scenes.length && starters.length !== 1) issues.push("起始场景必须且只能有 1 个");
  scenes.forEach((scene, index) => {
    const label = String(scene?.name || `场景 ${index + 1}`);
    if (!String(scene?.scene || "").trim()) issues.push(`${label}缺时间地点`);
    if (!String(scene?.opening || "").trim()) issues.push(`${label}缺开场`);
    const cast = Array.isArray(scene?.cast) ? scene.cast.filter(Boolean) : [];
    if (!cast.length) issues.push(`${label}没有 cast`);
    cast.forEach((name) => {
      if (!names.includes(String(name))) issues.push(`${label}的 cast「${name}」不在角色表里`);
    });
    const speaker = String(scene?.speaker || "").trim();
    if (speaker && !cast.includes(speaker)) issues.push(`${label}的 speaker 不在 cast 里`);
  });
  return issues;
}

export function characterFieldIssues(item: CreatorCharacter) {
  const issues = [];
  const name = String(item?.name || "某个角色");
  const description = String(item?.description || "").trim();
  const personality = String(item?.personality || "").trim();
  if (personality.length > 600) {
    issues.push(`${name}的性格 ${personality.length} 字，超过 600 字；把经历挪到描述或场景`);
  }
  if (description.length >= 40 && personality.includes(description)) {
    issues.push(`${name}的性格直接复述了描述，改成短行为倾向`);
  }
  if (String(item?.scenario || "").trim().length > 500) {
    issues.push(`${name}的场景超过 500 字，只写当下情境`);
  }
  return issues;
}

export function checkEnsemble(draft: CreatorDraft) {
  const issues = [];
  const entries = worldEntries(draft);
  const characters = ensembleCharacters(draft);
  const names = characters.map((item) => String(item.name || "").trim()).filter(Boolean);
  const opening = ensembleOpening(draft);
  if (!draft?.world?.book_name) issues.push("世界书缺书名");
  if (entries.length < 3) issues.push("世界书少于 3 条，场景容易发空");
  if (entries.length > 6) issues.push("世界书超过 6 条，先把场景收窄");
  entries.forEach((entry, index) => {
    if (!String(entry?.content || "").trim()) issues.push(`世界书第 ${index + 1} 条没有正文`);
    if (!entryKeys(entry).length) issues.push(`世界书第 ${index + 1} 条没有触发词`);
  });
  if (characters.length !== 3) issues.push("角色需要恰好 3 个");
  if (new Set(names).size !== names.length) issues.push("角色名有重复");
  characters.forEach((item) => {
    if (!item.name) issues.push("有角色缺名字");
    if (!String(item.description || "").trim()) issues.push(`${item.name || "某个角色"}缺身份/处境`);
    if (!String(item.personality || "").trim()) issues.push(`${item.name || "某个角色"}缺性格`);
    if (!String(item.scenario || "").trim()) issues.push(`${item.name || "某个角色"}缺入场场景`);
    if (!String(item.first_mes || "").trim()) issues.push(`${item.name || "某个角色"}缺开场白`);
    issues.push(...characterFieldIssues(item));
  });
  if (!String(opening.scene || "").trim()) issues.push("第一幕缺时间地点");
  if (!String(opening.text || "").trim()) issues.push("第一幕没有可开演的正文");
  if (!String(opening.speaker || "").trim()) issues.push("第一幕缺说话人");
  else if (!names.includes(String(opening.speaker))) issues.push("第一幕的说话人不在角色表里");
  return issues;
}

