// 工作台 · 角色卡正文编辑：描述、性格、场景、开场白、示例、PHI 与深度提示。
//
// 只读写 `api/characters/{id}`，不改聊天、不改 Actor 侧车。角色卡字段分工和酒馆
// 一致：description 写客观事实，personality 写短行为倾向，scenario 写当下情境，
// mes_example 写语气样本。编辑器里把这条规则直接写在字段提示上。
import { errorMessage, escapeAttr, escapeHtml, getJSON, putJSON, toast } from "./api.ts";
import { state } from "./state.ts";
import { $ } from "./dom.ts";
import { openModal } from "./actions.ts";
import { renderCharacterInspector } from "./inspector.ts";
import { renderCharacters } from "./characters.ts";
import { refreshContext } from "./context.ts";

const PERSONALITY_SOFT_LIMIT = 600;
const PERSONALITY_HARD_LIMIT = 1200;
const EXAMPLE_SOFT_LIMIT = 2000;

function textField(
  id: string,
  label: string,
  hint: string,
  value: string,
  rows: number,
  placeholder: string,
): string {
  return `
      <label class="field-input-label" style="display:block;margin-top:12px">
        <span style="display:flex;align-items:baseline;gap:8px">
          <span>${escapeHtml(label)}</span>
          <span class="spacer"></span>
          <span class="badge" id="${id}Count">0 字</span>
        </span>
        <span class="field-text dim" style="display:block;margin:2px 0 4px">${escapeHtml(hint)}</span>
        <textarea class="field-input" id="${id}" rows="${rows}" data-card-field placeholder="${escapeAttr(placeholder)}">${escapeHtml(value)}</textarea>
      </label>`;
}

function bindCounters() {
  const pairs: Array<[string, string, number]> = [
    ["cardDescription", "cardDescriptionCount", 0],
    ["cardPersonality", "cardPersonalityCount", PERSONALITY_SOFT_LIMIT],
    ["cardScenario", "cardScenarioCount", 0],
    ["cardFirstMes", "cardFirstMesCount", 0],
    ["cardMesExample", "cardMesExampleCount", EXAMPLE_SOFT_LIMIT],
    ["cardPostHistory", "cardPostHistoryCount", 0],
    ["cardDepthPrompt", "cardDepthPromptCount", 0],
  ];
  for (const [inputId, countId, soft] of pairs) {
    const input = $(`#${inputId}`) as HTMLTextAreaElement | null;
    const count = $(`#${countId}`);
    if (!input || !count) continue;
    const update = () => {
      const length = input.value.length;
      count.textContent = `${length} 字`;
      count.classList.toggle("warn", soft > 0 && length > soft);
    };
    input.addEventListener("input", update);
    update();
  }
}

/** 打开当前角色的正文编辑器；保存后立即刷新侧栏和上下文预估。 */
export async function openCharacterCardEditor() {
  const id = String(state.character?.id || "").trim();
  if (!id) return;

  // 用服务端最新卡，避免工作台里的是旧快照；顺手保留 avatar 等非正文字段。
  let card = state.character;
  try {
    card = await getJSON(`api/characters/${encodeURIComponent(id)}`);
  } catch (err: unknown) {
    toast(`读取角色卡失败：${errorMessage(err)}`, true);
  }
  if (!card) return;

  const depth = card.depth_prompt || {};
  const body = `
      <div class="modal-note">只改角色卡正文，不动聊天记录和 Actor 设置；保存后下一轮生成立刻生效。头像与内嵌世界书保持原样。</div>
      <label class="field-input-label" style="display:block;margin-top:6px">名称
        <input class="field-input" id="cardName" type="text" maxlength="64" value="${escapeAttr(card.name || "")}" placeholder="角色名">
      </label>
      ${textField(
        "cardDescription",
        "角色描述",
        "客观事实：外貌、身份、来历、能力、与谁有关系。不要在这里写性格判断。",
        card.description || "",
        7,
        "她三十岁上下，左眉有一道旧疤，在北境商会管账……",
      )}
      ${textField(
        "cardPersonality",
        "性格",
        "短行为倾向：矛盾、习惯、底线、说话方式。用几句话或短语，不要复述描述，也不要写成小作文。",
        card.personality || "",
        4,
        "嘴上算得清，遇到旧识会先让一步；不说硬话，但决定的事不回头。",
      )}
      ${textField(
        "cardScenario",
        "场景",
        "当下情境：时间、地点、谁在场、正在发生什么。只写这一段，不写完整经历。",
        card.scenario || "",
        4,
        "雪夜，客栈大堂，账本摊在柜台上，门外有人敲门。",
      )}
      ${textField(
        "cardFirstMes",
        "开场白",
        "这个角色说的第一句话；具体动作接一句会暴露欲望或秘密的话。",
        card.first_mes || "",
        4,
        "门没关严。她把笔搁下，先看了看来人的鞋。",
      )}
      ${textField(
        "cardMesExample",
        "示例对话",
        "语气样本。用 {{user}}: 与 {{char}}: 开头，多段用 <START> 分隔；靠前的段优先保留。",
        card.mes_example || "",
        7,
        "{{user}}: 住店。\n{{char}}: 先写字。名字写清楚。\n<START>\n{{user}}: 三号房住过谁？\n{{char}}: 住过的人都不记得自己住过。",
      )}
      ${textField(
        "cardSystemPrompt",
        "角色系统提示（可选）",
        "只在生成这个角色时覆盖预设的系统提示；留空表示用预设。",
        card.system_prompt || "",
        3,
        "留空用预设",
      )}
      ${textField(
        "cardPostHistory",
        "历史后置指令（可选）",
        "放在聊天历史之后的最后一道指令，管住本轮演法；留空表示用预设。",
        card.post_history_instructions || "",
        3,
        "保持角色口吻，不要替用户做决定。",
      )}
      <div class="field" style="margin-top:14px">
        <div class="field-head"><span class="field-label">深度提示（可选）</span><span class="spacer"></span><span class="badge">贴近生成点</span></div>
        <div class="field-text dim" style="margin:2px 0 4px">插在聊天历史靠后的位置，用来压住最容易跑偏的演法；不要重复整张角色卡。</div>
        <textarea class="field-input" id="cardDepthPrompt" rows="3" placeholder="例如：只写这个角色看到的、听到的；不写旁白，不替别人说话。">${escapeHtml(depth.prompt || "")}</textarea>
        <div style="display:flex;gap:10px;margin-top:8px">
          <label class="field-input-label" style="flex:1">深度（0–20，默认 4）
            <input class="field-input" id="cardDepth" type="number" min="0" max="20" step="1" value="${escapeAttr(String(depth.depth ?? 4))}">
          </label>
          <label class="field-input-label" style="flex:1">角色
            <select class="field-input" id="cardDepthRole">
              ${["system", "user", "assistant"].map((role) => `<option value="${role}"${(depth.role || "system") === role ? " selected" : ""}>${role}</option>`).join("")}
            </select>
          </label>
        </div>
      </div>`;

  openModal({
    title: `编辑角色卡 · ${card.name || id}`,
    body,
    confirmText: "保存角色卡",
    onOpen: () => bindCounters(),
    onConfirm: async () => {
      const name = ($("#cardName") as HTMLInputElement).value.trim();
      if (!name) throw new Error("角色名不能为空");
      const personality = ($("#cardPersonality") as HTMLTextAreaElement).value.trim();
      if (personality.length > PERSONALITY_HARD_LIMIT) {
        throw new Error(`性格 ${personality.length} 字，超过 ${PERSONALITY_HARD_LIMIT} 字上限；把经历挪到描述或场景里`);
      }
      const depthPrompt = ($("#cardDepthPrompt") as HTMLTextAreaElement).value.trim();
      const depthValue = Number(($("#cardDepth") as HTMLInputElement).value);
      if (!Number.isFinite(depthValue) || depthValue < 0 || depthValue > 20) {
        throw new Error("深度要填 0–20 的整数");
      }
      const payload = {
        ...card,
        name,
        description: ($("#cardDescription") as HTMLTextAreaElement).value.trim(),
        personality,
        scenario: ($("#cardScenario") as HTMLTextAreaElement).value.trim(),
        first_mes: ($("#cardFirstMes") as HTMLTextAreaElement).value.trim(),
        mes_example: ($("#cardMesExample") as HTMLTextAreaElement).value.trim(),
        system_prompt: ($("#cardSystemPrompt") as HTMLTextAreaElement).value.trim(),
        post_history_instructions: ($("#cardPostHistory") as HTMLTextAreaElement).value.trim(),
        depth_prompt: depthPrompt
          ? {
              prompt: depthPrompt,
              depth: Math.round(depthValue),
              role: ($("#cardDepthRole") as HTMLSelectElement).value,
            }
          : null,
      };
      const saved = await putJSON(`api/characters/${encodeURIComponent(id)}`, payload);
      state.character = { ...(state.character || {}), ...saved };
      const index = (state.characters || []).findIndex((item) => item.id === id);
      if (index >= 0) state.characters[index] = { ...state.characters[index], ...saved };
      renderCharacterInspector();
      renderCharacters();
      refreshContext(true);
      toast("角色卡已保存，下一轮生成生效");
    },
  });
}
