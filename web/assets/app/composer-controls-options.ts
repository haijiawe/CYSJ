// 工作台输入区 · 模式、视角、回复语言选项与查找。
export interface ComposerOption {
  id: string;
  label: string;
  hint: string;
  disabled?: boolean;
}
export interface LanguageOption extends ComposerOption {
  reply: string;
}

export const COMPOSER_STORE_PREFIX = "Dimworld.composer.";

export const MODES: ComposerOption[] = [
  { id: "narrative", label: "叙事模式", hint: "环境、动作、对白都写" },
  { id: "dialogue", label: "对话模式", hint: "只写台词和必要动作" },
  { id: "novel", label: "小说模式", hint: "场景页排版，结尾给可选行动" },
];
export const PERSPECTIVES: ComposerOption[] = [
  { id: "first_person", label: "第一人称", hint: "玩家在场，只知道自己的感官" },
  { id: "third_limited", label: "第三人称有限", hint: "镜头跟随主角，不能穿墙、不全知" },
  {
    id: "third_omniscient",
    label: "第三人称全知",
    hint: "回放/小说化专用，实时场景不可用",
    disabled: true,
  },
];
export const LANGUAGES: LanguageOption[] = [
  { id: "中文", label: "中文", hint: "默认", reply: "简体中文" },
  { id: "English", label: "English", hint: "英文回复", reply: "英文（English）" },
  { id: "日本語", label: "日本語", hint: "日文回复", reply: "日文（日本語）" },
  { id: "한국어", label: "한국어", hint: "韩文回复", reply: "韩文（한국어）" },
];

export function modeOf(id: string) {
  return MODES.find((mode) => mode.id === id) || MODES[0];
}

export function perspectiveOf(id: string) {
  return PERSPECTIVES.find((perspective) => perspective.id === id) || PERSPECTIVES[0];
}

export function languageOf(id: string) {
  return LANGUAGES.find((language) => language.id === id) || LANGUAGES[0];
}