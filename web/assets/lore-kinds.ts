// 世界设定分类的稳定键与显示名；后台设定面板、世界书编辑器共用。
export const LORE_KINDS = [
  { key: "", label: "全部" },
  { key: "item", label: "物品" },
  { key: "faction", label: "势力" },
  { key: "nation", label: "国家" },
  { key: "location", label: "地点" },
  { key: "event", label: "历史事件" },
  { key: "rule", label: "规则体系" },
  { key: "race", label: "种族生物" },
  { key: "profession", label: "职业技能" },
  { key: "relation", label: "关系" },
  { key: "other", label: "其他" },
] as const;

export function loreKindLabel(kind: string | undefined): string {
  return LORE_KINDS.find((item) => item.key === (kind || ""))?.label || "未分类";
}