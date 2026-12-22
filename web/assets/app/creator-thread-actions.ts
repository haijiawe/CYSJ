// 驻团设定师 · 草稿线程点击事件：模板、目录浏览、草稿箱、审稿、撤销、回滚与采用。
import { errorMessage, postJSON, toast } from "./api.ts";
import { $ } from "./dom.ts";
import { askConfirm, askText } from "./dialogs.ts";
import { novelReview } from "./creator-fields.ts";
import { workspaceParent } from "./creator-novel-view.ts";
import type { CreatorCardData, CreatorDraft } from "./creator-types.ts";

export interface CreatorThreadActionsDeps {
  ensembleTemplates: Record<string, string>;
  closeCreator: () => void;
  openStarterLibrary: (kind: "templates" | "worlds") => void;
  loadAgentDrafts: (path: string) => void | Promise<void>;
  getWorkspacePath: () => string;
  openAgentDraftFile: (path: string) => void | Promise<void>;
  searchNovelProjects: (query: unknown) => Promise<void>;
  drafts: Map<number, CreatorCardData>;
  cardHtml: (id: number, data: CreatorCardData) => string;
  persistNovelProject: (data: CreatorCardData, note?: string) => Promise<unknown>;
  remixNovel: (data: CreatorCardData, instruction: string) => Promise<void>;
  getProjectId: () => string;
  openNovelProject: (id: string) => Promise<void>;
  openNovelSource: (hash: string) => Promise<void>;
  adopt: (id: string, button: HTMLButtonElement) => Promise<void>;
  generate: (brief: string) => void | Promise<void>;
  setPendingPrevious: (draft: CreatorDraft | null) => void;
  getLastBrief: () => string;
}

export function createCreatorThreadActions(deps: CreatorThreadActionsDeps) {
  const {
    ensembleTemplates,
    closeCreator,
    openStarterLibrary,
    loadAgentDrafts,
    getWorkspacePath,
    openAgentDraftFile,
    searchNovelProjects,
    drafts,
    cardHtml,
    persistNovelProject,
    remixNovel,
    getProjectId,
    openNovelProject,
    openNovelSource,
    adopt,
    generate,
    setPendingPrevious,
    getLastBrief,
  } = deps;

  async function handleCreatorThreadClick(event: MouseEvent) {    const libraryButton = (event.target as HTMLElement).closest<HTMLElement>("[data-open-library]");
    if (libraryButton) {
      closeCreator();
      openStarterLibrary(libraryButton.dataset.openLibrary === "templates" ? "templates" : "worlds");
      return;
    }
    const template = (event.target as HTMLElement).closest<HTMLElement>("[data-ensemble-template]");
    if (template) {
      const prompt = ensembleTemplates[template.dataset.ensembleTemplate || ""];
      if (prompt) {
        const brief = $("#creatorBrief") as HTMLTextAreaElement | null;
        if (brief) {
          brief.value = prompt;
          brief.focus();
        }
        document.querySelectorAll<HTMLElement>("[data-ensemble-template]").forEach((button) => {
          button.classList.toggle("on", button === template);
        });
        const hint = $("#creatorHint");
        if (hint) hint.textContent = "模板已填入 · 可直接生成，也可先修改";
      }
      return;
    }
    const upButton = (event.target as HTMLElement).closest("[data-agent-up]");
    if (upButton) {
      await loadAgentDrafts(workspaceParent(getWorkspacePath()));
      return;
    }
    const dirButton = (event.target as HTMLElement).closest("[data-agent-dir]");
    if (dirButton) {
      await loadAgentDrafts(dirButton.dataset.agentDir || ".");
      return;
    }
    const fileButton = (event.target as HTMLElement).closest("[data-agent-file]");
    if (fileButton) {
      await openAgentDraftFile(fileButton.dataset.agentFile || "");
      return;
    }
    if ((event.target as HTMLElement).closest("[data-agent-preview-close]")) {
      const preview = $("#agentDraftPreview");
      if (preview) {
        preview.hidden = true;
        preview.innerHTML = "";
      }
      return;
    }
    const searchButton = (event.target as HTMLElement).closest("[data-novel-search]");
    if (searchButton) {
      await searchNovelProjects($("#novelProjectSearch")?.value || "");
      return;
    }
    const appendButton = (event.target as Element).closest<HTMLElement>("[data-adopt-append]");
    if (appendButton) {
      await adopt(appendButton.dataset.adoptAppend || "", appendButton as HTMLButtonElement);
      return;
    }
    const adoptButton = (event.target as Element).closest<HTMLElement>("[data-adopt]");
    if (adoptButton) {
      await adopt(adoptButton.dataset.adopt || "", adoptButton as HTMLButtonElement);
      return;
    }
    const acceptReviewButton = (event.target as HTMLElement).closest("[data-review-accept]");
    if (acceptReviewButton) {
      const id = Number(acceptReviewButton.dataset.reviewAccept);
      const data = drafts.get(id);
      const key = acceptReviewButton.dataset.reviewKey || "";
      if (!data?.draft || !key) return;
      const accepted = new Set(Array.isArray(data.acceptedReviewKeys) ? data.acceptedReviewKeys : []);
      if (accepted.has(key)) accepted.delete(key);
      else accepted.add(key);
      data.acceptedReviewKeys = [...accepted];
      data.ignoredReviewKeys = (Array.isArray(data.ignoredReviewKeys) ? data.ignoredReviewKeys : []).filter((item) => item !== key);
      const card = acceptReviewButton.closest(".draft-card");
      if (card) card.outerHTML = cardHtml(id, data);
      await persistNovelProject(data, "审稿状态");
      return;
    }
    const ignoreReviewButton = (event.target as HTMLElement).closest("[data-review-ignore]");
    if (ignoreReviewButton) {
      const id = Number(ignoreReviewButton.dataset.reviewIgnore);
      const data = drafts.get(id);
      const key = ignoreReviewButton.dataset.reviewKey || "";
      if (!data?.draft || !key) return;
      const ignored = new Set(Array.isArray(data.ignoredReviewKeys) ? data.ignoredReviewKeys : []);
      if (ignored.has(key)) ignored.delete(key);
      else ignored.add(key);
      data.ignoredReviewKeys = [...ignored];
      if (ignored.has(key)) {
        data.acceptedReviewKeys = (Array.isArray(data.acceptedReviewKeys) ? data.acceptedReviewKeys : []).filter((item) => item !== key);
      }
      const card = ignoreReviewButton.closest(".draft-card");
      if (card) card.outerHTML = cardHtml(id, data);
      await persistNovelProject(data, "审稿状态");
      return;
    }
    const fixReviewButton = (event.target as HTMLElement).closest("[data-fix-selected]");
    if (fixReviewButton) {
      const id = Number(fixReviewButton.dataset.fixSelected);
      const data = drafts.get(id);
      if (!data?.draft) return;
      const card = fixReviewButton.closest(".draft-card");
      const picked = [...(card?.querySelectorAll("[data-review-pick]:checked") || [])]
        .map((box) => Number(box.dataset.reviewIndex))
        .filter((index) => Number.isInteger(index) && index >= 0);
      if (!picked.length) {
        toast("先勾选要修的审稿问题", true);
        return;
      }
      const review = novelReview(data.draft);
      const lines = picked
        .filter((index) => review[index])
        .map((index) => {
          const issue = review[index];
          const target = [issue.target_type, issue.target_id, issue.field]
            .filter(Boolean)
            .join(" / ");
          return `${index + 1}. ${target ? `[${target}] ` : ""}${issue.detail}${issue.evidence ? `（依据：${issue.evidence}）` : ""}${issue.fix ? `（建议：${issue.fix}）` : ""}`;
        });
      const instruction = `只修下面这些审稿问题，其他世界书、角色、场景、大纲和开局包保持不变；不要新增原文没有的事实，也不要重写没有问题的部分。\n${lines.join("\n")}\n输出完整 JSON。`;
      await remixNovel(data, instruction);
      return;
    }
    const undoButton = (event.target as HTMLElement).closest("[data-undo-project]");
    if (undoButton) {
      const projectId = undoButton.dataset.undoProject || getProjectId();
      const label = undoButton.dataset.undoLabel || "最后一章";
      const index = undoButton.dataset.undoIndex;
      const count = Number(undoButton.dataset.undoCount || 1);
      if (!projectId) return;
      if (!(await askConfirm(`撤销到「${label}」之前？将回退 ${count} 章，删除这些章节采用时新增的场景和角色，不能撤销。`, { title: "撤销章节", confirmLabel: "撤销" }))) return;
      try {
        (undoButton as HTMLButtonElement).disabled = true;
        const body = index ? { chapter_index: Number(index) } : {};
        const result = await postJSON(
          `api/creator/novel/projects/${encodeURIComponent(projectId)}/undo`,
          body,
        );
        toast(`已回退 ${result.undone_chapters?.length ?? 1} 章，还剩 ${result.remaining_chapters ?? 0} 章`);
        await openNovelProject(projectId);
      } catch (err: unknown) {
        (undoButton as HTMLButtonElement).disabled = false;
        toast(`撤销失败：${errorMessage(err)}`, true);
      }
      return;
    }
    const restoreButton = (event.target as HTMLElement).closest("[data-restore-version]");
    if (restoreButton) {
      const projectId = restoreButton.dataset.restoreProject || getProjectId();
      if (!projectId) return;
      if (!(await askConfirm("回滚到这个版本？当前草稿会先自动保存成一版。", { title: "回滚版本", confirmLabel: "回滚" }))) return;
      try {
        await postJSON(`api/creator/novel/projects/${encodeURIComponent(projectId)}/restore`, {
          version: Number(restoreButton.dataset.restoreVersion),
        });
        toast("已回滚到选中版本");
        await openNovelProject(projectId);
      } catch (err: unknown) {
        toast(`回滚失败：${errorMessage(err)}`, true);
      }
      return;
    }
    const openSourceButton = (event.target as HTMLElement).closest("[data-open-source]");
    if (openSourceButton) {
      await openNovelSource(openSourceButton.dataset.openSource || "");
      return;
    }
    const openProjectButton = (event.target as HTMLElement).closest("[data-open-project]");
    if (openProjectButton) {
      await openNovelProject(openProjectButton.dataset.openProject || "");
      return;
    }
    const remixButton = (event.target as HTMLElement).closest("[data-remix]");
    if (remixButton) {
      const data = drafts.get(Number(remixButton.dataset.remix));
      if (!data?.draft) return;
      const instruction = await askText({
        title: "按我的要求改",
        message: "你想怎么改？例如：把大纲改成我穿越到三国，自带皇帝系统；其他角色和世界保留。",
        placeholder: "描述修改方向",
        multiline: true,
        confirmLabel: "开始改",
      });
      if (instruction?.trim()) await remixNovel(data, instruction.trim());
      return;
    }
    const revise = (event.target as HTMLElement).closest("[data-revise]");
    if (revise) {
      const data = drafts.get(Number(revise.dataset.revise));
      if (!data) return;
      setPendingPrevious(data.draft);
      const brief = $("#creatorBrief");
      if (brief) {
        const issues = data.issues || [];
        brief.value = issues.length
          ? `在上一版基础上修复：${issues.join("；")}。保持未提到的字段不变。`
          : "在上一版基础上改：";
        brief.focus();
        brief.setSelectionRange(brief.value.length, brief.value.length);
      }
      return;
    }
    const again = (event.target as HTMLElement).closest("[data-again]");
    if (again) {
      const data = drafts.get(Number(again.dataset.again));
      const base = data?.brief || getLastBrief() || "";
      setPendingPrevious(null);
      generate(base ? `${base}\n换一个方向，不要重复上一版。` : "换一个方向，不要重复上一版。");
    }
  }

  return { handleCreatorThreadClick };
}