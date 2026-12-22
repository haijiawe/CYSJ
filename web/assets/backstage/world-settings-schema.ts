// 后台世界设定 · 分类基础字段表与字段提示。
// 数据只描述各类设定对象的通用字段，不包含任何运行态。
export interface EntryBaseField {
  key: string;
  label: string;
  placeholder?: string;
  long?: boolean;
  /// 核心字段是所有题材都适用的基础；可选字段是常见题材的扩展项，按需填写。
  optional?: boolean;
  /// 固定字段是对象的核心设定，通常不随剧情改写；可变字段是当前状态，可随剧情推进更新。
  mutable?: boolean;
}

export const KIND_BASE_FIELDS: Record<string, EntryBaseField[]> = {
  item: [
    { key: "类别", label: "类型", placeholder: "法宝 / 丹药 / 兵器 / 消耗品" },
    { key: "外观", label: "外观与特征", long: true },
    { key: "效果", label: "用途 / 效果", long: true },
    { key: "来源", label: "来源 / 产地" },
    { key: "持有者", label: "持有者 / 归属", mutable: true },
    { key: "品阶", label: "品阶 / 稀有度", placeholder: "凡品 / 灵品 / 传说", optional: true, mutable: true },
    { key: "代价", label: "代价 / 副作用", long: true, optional: true },
    { key: "规则限制", label: "使用限制", optional: true },
  ],
  faction: [
    { key: "类型", label: "势力类型", placeholder: "宗门 / 公司 / 帮派 / 组织" },
    { key: "领袖", label: "领袖 / 负责人", mutable: true },
    { key: "驻地", label: "驻地 / 总部", mutable: true },
    { key: "立场", label: "立场 / 阵营", mutable: true },
    { key: "目标", label: "核心目标", long: true, mutable: true },
    { key: "成员构成", label: "成员构成", long: true, mutable: true },
    { key: "资源实力", label: "资源 / 实力", long: true, optional: true, mutable: true },
    { key: "敌友关系", label: "盟友 / 敌对", optional: true, mutable: true },
    { key: "加入条件", label: "加入条件 / 规矩", optional: true },
  ],
  nation: [
    { key: "政体", label: "政体 / 统治方式", mutable: true },
    { key: "首都", label: "首都 / 权力中心", mutable: true },
    { key: "领土范围", label: "领土 / 疆域", mutable: true },
    { key: "人口", label: "人口规模", mutable: true },
    { key: "种族构成", label: "种族 / 民族构成", optional: true },
    { key: "信仰", label: "信仰 / 宗教", optional: true },
    { key: "经济资源", label: "经济 / 资源", long: true, optional: true, mutable: true },
    { key: "军力", label: "军事力量", long: true, optional: true, mutable: true },
    { key: "法律禁忌", label: "法律 / 禁忌", long: true, optional: true, mutable: true },
    { key: "外交关系", label: "外交关系", optional: true, mutable: true },
  ],
  location: [
    { key: "类型", label: "地点类型", placeholder: "城市 / 遗迹 / 宗门 / 自然地貌" },
    { key: "上级区域", label: "上级区域 / 归属" },
    { key: "位置交通", label: "位置 / 交通" },
    { key: "地形环境", label: "地形 / 环境", long: true },
    { key: "控制势力", label: "控制势力 / 居民", mutable: true },
    { key: "气候", label: "气候 / 天气", optional: true },
    { key: "危险", label: "危险 / 禁忌", long: true, optional: true, mutable: true },
    { key: "入口规则", label: "入口 / 进入规则", long: true, optional: true },
    { key: "资源", label: "资源 / 常见物产", optional: true, mutable: true },
    { key: "氛围", label: "氛围 / 印象", optional: true, mutable: true },
  ],
  event: [
    { key: "时间", label: "发生时间" },
    { key: "地点", label: "发生地点" },
    { key: "参与者", label: "参与者 / 双方" },
    { key: "起因", label: "起因", long: true },
    { key: "经过", label: "经过", long: true },
    { key: "结果", label: "结果 / 影响", long: true },
    { key: "遗留", label: "遗留问题 / 现状", long: true, optional: true, mutable: true },
    { key: "相关势力", label: "相关势力 / 人物", optional: true },
  ],
  rule: [
    { key: "类别", label: "规则类别", placeholder: "力量体系 / 世界铁律 / 禁忌" },
    { key: "适用范围", label: "适用范围", long: true },
    { key: "触发条件", label: "触发条件", long: true },
    { key: "效果", label: "效果 / 作用", long: true },
    { key: "代价", label: "代价 / 消耗", long: true },
    { key: "例外", label: "例外 / 漏洞", long: true, optional: true },
    { key: "违反后果", label: "违反后果", long: true, optional: true },
    { key: "来源", label: "来源 / 制定者", optional: true },
  ],
  race: [
    { key: "类型", label: "种族 / 生物类型" },
    { key: "外形特征", label: "外形特征", long: true },
    { key: "栖息地", label: "栖息地 / 分布" },
    { key: "优势", label: "能力 / 优势", long: true },
    { key: "弱点", label: "弱点 / 限制", long: true },
    { key: "寿命", label: "寿命 / 生命周期", optional: true },
    { key: "社会结构", label: "社会结构 / 习性", long: true, optional: true },
    { key: "繁衍数量", label: "繁衍 / 数量", optional: true, mutable: true },
    { key: "文化信仰", label: "文化 / 信仰", optional: true },
  ],
  profession: [
    { key: "类型", label: "职业 / 流派类型" },
    { key: "核心能力", label: "核心能力", long: true },
    { key: "入门门槛", label: "入门门槛 / 要求", long: true },
    { key: "成长体系", label: "成长 / 进阶体系", long: true },
    { key: "流派分支", label: "流派 / 分支", optional: true },
    { key: "装备工具", label: "装备 / 工具", optional: true },
    { key: "社会地位", label: "社会地位 / 收入", optional: true },
    { key: "代表人物", label: "代表人物 / 组织", optional: true },
  ],
  relation: [
    { key: "双方", label: "关系双方" },
    { key: "关系类型", label: "关系类型", placeholder: "同盟 / 敌对 / 从属 / 亲缘" },
    { key: "状态", label: "当前状态 / 强度", mutable: true },
    { key: "起因", label: "关系起因", long: true },
    { key: "现状", label: "当前局势", long: true, mutable: true },
    { key: "共同利益", label: "共同利益", long: true, optional: true, mutable: true },
    { key: "矛盾风险", label: "矛盾 / 风险", long: true, optional: true, mutable: true },
    { key: "持续时间", label: "持续时间 / 期限", optional: true, mutable: true },
  ],
  other: [
    { key: "类别", label: "补充类别" },
    { key: "关键信息", label: "关键信息", long: true },
    { key: "备注", label: "补充说明", long: true },
  ],
};


export const KIND_FIELD_HINTS: Record<string, string> = {
  item: "核心：类型、外观、用途效果、来源、归属；可选：品阶、代价、使用限制",
  faction: "核心：类型、领袖、驻地、立场、目标、成员构成；可选：资源、敌友、加入条件",
  nation: "核心：政体、首都、领土、人口；可选：种族、信仰、经济、军力、法律、外交",
  location: "核心：类型、上级区域、位置、地形环境、控制势力；可选：气候、危险、入口、资源、氛围",
  event: "核心：时间、地点、参与者、起因、经过、结果；可选：遗留、相关势力",
  rule: "核心：类别、适用范围、触发条件、效果、代价；可选：例外、违反后果、来源",
  race: "核心：类型、外形、栖息地、优势、弱点；可选：寿命、社会结构、繁衍、文化",
  profession: "核心：类型、核心能力、入门门槛、成长体系；可选：流派、装备、地位、代表人物",
  relation: "核心：双方、关系类型、状态、起因、现状；可选：共同利益、矛盾风险、期限",
  other: "核心：类别、关键信息、备注；其他题材信息请用下面的自定义字段",
};

