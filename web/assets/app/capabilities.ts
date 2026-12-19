// 工作台 · 能力速览：把分散在设定师、幕间与数据管理里的能力收成一张可直达的清单。
import { EVENTS } from "../events.ts";
import { closeModal, openModal } from "./modal.ts";
import { openStarterLibrary } from "./starter-library.ts";

type CapabilityDestination =
  | "start"
  | "library"
  | "ensemble"
  | "novel"
  | "world"
  | "expressions"
  | "inter"
  | "lineage"
  | "data";

interface CapabilityCard {
  no: string;
  tag: string;
  title: string;
  desc: string;
  actions: Array<{ label: string; destination: CapabilityDestination }>;
}

const CAPABILITY_CARDS: CapabilityCard[] = [
  {
    no: "01",
    tag: "开场",
    title: "单聊、群聊，都能开演",
    desc: "选一张角色卡直接对话，或者直接载入现成的示例世界；也可以把几张卡放进同一场，角色会按各自立场接话、沉默或反驳。",
    actions: [
      { label: "直接开聊", destination: "start" },
      { label: "逛示例世界", destination: "library" },
      { label: "一键成团", destination: "ensemble" },
    ],
  },
  {
    no: "02",
    tag: "改编",
    title: "把小说变成可演的世界",
    desc: "导入整本小说，自动梳理人物、设定与场景，再挑一幕直接开演。",
    actions: [{ label: "导入小说", destination: "novel" }],
  },
  {
    no: "03",
    tag: "记忆",
    title: "设定会在合适的时候出现",
    desc: "世界书按场景自动带入；聊过的重要事情会被记住、整理，并在后面重新想起。",
    actions: [{ label: "打开世界书", destination: "world" }],
  },
  {
    no: "04",
    tag: "表现",
    title: "表情、立绘与语音",
    desc: "角色用颜文字和小表情回应，立绘随情绪切换；输入区的「语音」支持免提对话。",
    actions: [{ label: "展开表情菜单", destination: "expressions" }],
  },
  {
    no: "05",
    tag: "回看",
    title: "每一幕都留得下",
    desc: "在幕间回看对话、写书签、看时间线；开过的平行线收在「剧情分支」里。",
    actions: [
      { label: "打开幕间", destination: "inter" },
      { label: "剧情分支", destination: "lineage" },
    ],
  },
  {
    no: "06",
    tag: "本地",
    title: "本地优先，数据在你自己手里",
    desc: "角色、聊天、记忆和世界书保存在这台电脑。可把一整个「世界包」打包迁移，也能整库备份、导出会话或单独带走角色卡。",
    actions: [{ label: "管理本地数据", destination: "data" }],
  },
];

function click(selector: string): void {
  document.querySelector<HTMLElement>(selector)?.click();
}

function openCreator(kind: string): void {
  const panel = document.querySelector("#creatorPanel");
  if (panel && panel.getAttribute("aria-hidden") === "false") {
    click(`#creatorTabs [data-kind="${kind}"]`);
    return;
  }
  document.dispatchEvent(new CustomEvent(EVENTS.openCreator, { detail: { kind, fromAgent: true } }));
  window.setTimeout(() => click(`#creatorTabs [data-kind="${kind}"]`), 60);
}

function runDestination(destination: string): void {
  switch (destination as CapabilityDestination) {
    case "start": {
      const title = (document.querySelector("#chatTitle")?.textContent || "").replace(/\s+/g, " ").trim();
      if (title && title !== "未选择角色" && title !== "未选择场景" && title !== "—") {
        document.querySelector<HTMLElement>("#composerInput")?.focus();
      } else {
        openCreator("character");
      }
      break;
    }
    case "library":
      openStarterLibrary("worlds");
      break;
    case "ensemble":
      openCreator("ensemble");
      break;
    case "novel":
      openCreator("novel");
      break;
    case "world":
      click('[data-tab-jump="world"]');
      break;
    case "expressions":
      click("#textExpressionBtn");
      break;
    case "inter":
      click("#interBtn");
      break;
    case "lineage":
      click("#lineageBtn");
      break;
    case "data":
      click("#topMoreBtn");
      break;
    default:
      break;
  }
}

export function openCapabilityGuide(): void {
  const cards = CAPABILITY_CARDS.map((card) => `
    <article class="capability-card">
      <div class="capability-card-top"><span class="capability-no">${card.no}</span><span class="capability-tag">${card.tag}</span></div>
      <h3>${card.title}</h3>
      <p>${card.desc}</p>
      <div class="capability-actions">
        ${card.actions.map((action) => `<button type="button" class="ghost-btn" data-cap-destination="${action.destination}">${action.label}</button>`).join("")}
      </div>
    </article>`).join("");
  openModal({
    title: "能力速览",
    wide: true,
    confirmText: "关闭",
    body: `<div class="modal-scroll-panel capability-panel"><div class="capability-lead">除了聊天，次元世界还有这些常用能力。点任意一项，直接打开对应功能。</div><div class="capability-grid">${cards}</div></div>`,
    onConfirm: () => closeModal(),
    onOpen: () => {
      const body = document.querySelector<HTMLElement>("#modalBody");
      if (!body) return;
      body.onclick = (event: MouseEvent) => {
        const target = event.target instanceof Element ? event.target.closest<HTMLElement>("[data-cap-destination]") : null;
        if (!target) return;
        const destination = target.dataset.capDestination || "";
        closeModal(true);
        window.setTimeout(() => runDestination(destination), 50);
      };
    },
  });
}