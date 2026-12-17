// 工作台 · 场景：同名成员提示条与合并。
//
// 只读扫描与一次显式合并；合并后回刷场景目录、角色列表和导航。
import { postJSON, getJSON, toast } from "./api.ts";
import { askConfirm } from "./dialogs.ts";
import { $ } from "./dom.ts";
import { state } from "./state.ts";
import { loadCharacters } from "./characters.ts";

interface DuplicateGroupInfo {
  name: string;
  kept_id: string;
  duplicate_ids: string[];
}

interface DuplicateScanInfo {
  group_id: string;
  group_name: string;
  duplicate_groups: DuplicateGroupInfo[];
}

let duplicateScans: DuplicateScanInfo[] = [];

function duplicateCounts(scans: DuplicateScanInfo[]) {
  let groups = 0;
  let cards = 0;
  for (const scan of scans) {
    groups += scan.duplicate_groups.length;
    for (const duplicate of scan.duplicate_groups) cards += duplicate.duplicate_ids.length;
  }
  return { groups, cards };
}

/** 读取“哪些群有同名成员”，只更新提示条，不改任何数据。 */
export async function loadDuplicateHint() {
  const bar = $("#sceneDupes");
  const text = $("#sceneDupesText");
  if (!bar || !text) return;
  try {
    const scans = await getJSON("api/groups/duplicates");
    duplicateScans = Array.isArray(scans) ? scans : [];
  } catch {
    duplicateScans = [];
  }
  if (!duplicateScans.length) {
    bar.hidden = true;
    return;
  }
  const { groups, cards } = duplicateCounts(duplicateScans);
  text.textContent = `${groups} 组同名成员 · ${cards} 张重复卡`;
  bar.title = duplicateScans
    .map((scan) =>
      `${scan.group_name}：${scan.duplicate_groups.map((item) => item.name).join("、")}`,
    )
    .join("\n");
  bar.hidden = false;
}

export async function mergeDuplicates() {
  if (!duplicateScans.length) return;
  const detail = duplicateScans
    .map((scan) => `${scan.group_name}：${scan.duplicate_groups.map((item) => item.name).join("、")}`)
    .join("\n");
  const confirmed = await askConfirm(
    `合并同名成员？每个名字只保留一张卡，历史消息里的引用会改到保留者，原始文件先备份到 data/backups。\n\n${detail}`,
    { title: "合并同名成员", confirmLabel: "合并" },
  );
  if (!confirmed) return;
  const button = $("#sceneDupesBtn") as HTMLButtonElement | null;
  if (button) button.disabled = true;
  try {
    let removed = 0;
    let rewritten = 0;
    for (const scan of duplicateScans) {
      const report = await postJSON(
        `api/groups/${encodeURIComponent(scan.group_id)}/merge-duplicates`,
        {},
      );
      removed += Number(report?.removed_members) || 0;
      rewritten += Number(report?.rewritten_chats) || 0;
    }
    toast(`已合并 ${removed} 个重复成员，修正 ${rewritten} 个会话`);
    // 合并完成才回刷场景侧，动态载入避免 scene-duplicates ↔ scenes 静态循环。
    const { loadSceneCatalog, renderSceneNav } = await import("./scenes.ts");
    await loadSceneCatalog();
    await loadCharacters(false);
    const sceneId = state.scene?.id;
    if (sceneId) {
      const refreshed = state.scenes.find((item) => item.id === sceneId);
      if (refreshed) state.scene = refreshed;
    }
    renderSceneNav();
    await loadDuplicateHint();
  } catch (err: unknown) {
    toast(`合并失败：${(err as Error).message || err}`, true);
  } finally {
    if (button) button.disabled = false;
  }
}
