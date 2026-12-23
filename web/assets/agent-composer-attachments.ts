// Agent 输入区 · 附件类型识别与展示格式化。
export const ATTACH_LIMIT_BYTES = 32 * 1024 * 1024;
export const ATTACH_LIMIT_COUNT = 12;

export function humanFileSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

export function attachmentKindLabel(kind: string): string {
  const labels: Record<string, string> = {
    image: "图片",
    text: "文本",
    pdf: "PDF",
    audio: "音频",
    video: "视频",
  };
  return labels[kind] || "文件";
}

export function attachmentIcon(kind: string): string {
  switch (kind) {
    case "image": return "图";
    case "text": return "文";
    case "pdf": return "PDF";
    case "audio": return "声";
    case "video": return "影";
    default: return "件";
  }
}

export function guessAttachmentKind(file: File): string {
  const type = (file.type || "").toLowerCase();
  if (type.startsWith("image/")) return "image";
  if (type === "application/pdf") return "pdf";
  if (type.startsWith("audio/")) return "audio";
  if (type.startsWith("video/")) return "video";
  if (type.startsWith("text/") || /(json|xml|javascript|typescript)/.test(type)) return "text";
  const ext = (file.name.split(".").pop() || "").toLowerCase();
  if (["md", "markdown", "txt", "log", "csv", "json", "yaml", "yml", "toml", "rs", "py", "ts", "tsx", "js", "html", "css", "sh"].includes(ext)) {
    return "text";
  }
  if (["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"].includes(ext)) return "image";
  return "file";
}