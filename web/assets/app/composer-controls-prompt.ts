// 工作台输入区 · 生成请求附带的模式与语言约束。
import { state } from "./state.ts";
import { languageOf, perspectiveOf } from "./composer-controls-options.ts";

/**
 * 生成请求附带的输出约束。只有偏离默认「叙事 + 中文」时才追加，避免每轮
 * 都重复一段默认提示词。
 */
export function composerInstruction() {
  const parts = [];
  if (state.composerMode === "novel") {
    parts.push([
      "【输出模式·互动小说】",
      "这一回合要像小说正文，不像聊天回复。只写当前角色能看见、听见、做到的事；不要替玩家行动，不要写玩家的内心，不要解释你在写作。",
      "每段只做一件事，段首用标记，正文自然：",
      "【场景】环境、光线、声音、气味",
      "【动作】具体动作或身体反应，至少一个能被看见的细节",
      "【对白】角色名：「台词」",
      "【内心】只写当前角色自己知道、且不会直接被玩家听见的念头，少量使用",
      "角色可以沉默、转身、拒绝回答、谈条件；不要每段都笑，不要用“微微一笑”“眼中闪过”这类通用动作。",
      "正文结束后另起一行，严格给三个可执行行动，每行一个：",
      "【选项】具体动作或对白",
      "【选项】具体动作或对白",
      "【选项】具体动作或对白",
    ].join("\n"));
  } else if (state.composerMode === "dialogue") {
    parts.push("【输出模式】对话模式：只写角色台词和必要动作，不写环境描写、旁白和内心独白。");
  }
  const language = languageOf(state.composerLanguage);
  if (language.id !== "中文") {
    parts.push(`【输出语言】请用${language.reply}回复。`);
  }
  return parts.join("\n");
}

/** 当前场景镜头层；/scene 与 /narrate 都按这个值走。 */
export function composerPerspective() {
  return perspectiveOf(state.composerPerspective).id;
}