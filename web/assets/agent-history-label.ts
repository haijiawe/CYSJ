// 历史列表的短标题只做显示，完整目标仍由 title 保留。
export function historyGoalLabel(goal: unknown) {
  const full = String(goal || "").trim();
  if (!full) return "未命名运行";
  let label = full.replace(/^(请你|请|帮我|麻烦你|麻烦)[，,、\s]*/u, "");
  // 去掉“用 memory.write”“先调用 chat.search 工具”这类命令前缀，
  // 让标题从真正要做的事开始，而不是从工具名开始。
  label = label
    .replace(/^(先)?(必须)?(调用|使用|用)\s*[A-Za-z][\w.-]*(?:\s*工具)?[，,、\s]*/u, "")
    .replace(/^记住[：:，,、\s]*/u, "");
  const stop = label.search(/[，。；！？!?;\n]/u);
  if (stop > 0) label = label.slice(0, stop);
  // 整句被引号包住时（memory.write 这类）只留引号里的内容。
  if (/^[‘’“”"'].*[‘’“”"']$/u.test(label)) label = label.slice(1, -1);
  const chars = Array.from(label);
  if (chars.length > 18) label = `${chars.slice(0, 18).join("")}…`;
  return label || full;
}
