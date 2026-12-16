// 设定师 · 主按钮忙碌态。模式读取器由 creator.ts 注册，避免 research 模块反向依赖 creator。
let readKind: () => string = () => "character";

export function bindCreatorKind(reader: () => string): void {
  readKind = reader;
}

export function setBusy(busy: boolean): void {
  const button = document.querySelector<HTMLButtonElement>("#creatorGo");
  if (!button) return;
  const kind = readKind();
  const label =
    kind === "research"
      ? "查资料"
      : kind === "ensemble"
        ? "生成一组"
        : kind === "novel"
          ? "拆这一章"
          : "写一版";
  const working =
    kind === "research"
      ? "查资料…"
      : kind === "ensemble"
        ? "搭班底…"
        : kind === "novel"
          ? "读这一章…"
          : "写一版…";
  button.disabled = busy;
  button.textContent = busy ? working : label;
}