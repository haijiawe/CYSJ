// 角色立绘资产：主立绘、三视图、表情差分等图片的元数据。
// 图片本身由存储层写在 `data/character_assets/<角色 id>/`，这里只放类型与稳定文案。

use super::*;

/// 角色立绘资产分类；前三个是常用槽位，`other` 留给额外参考图。
pub const CHARACTER_ASSET_KINDS: [(&str, &str); 4] = [
    ("portrait", "主立绘"),
    ("turnaround", "三视图"),
    ("expression", "表情差分"),
    ("other", "其他参考"),
];

pub fn is_character_asset_kind(kind: &str) -> bool {
    CHARACTER_ASSET_KINDS.iter().any(|(key, _)| *key == kind)
}

pub fn character_asset_kind_label(kind: &str) -> &'static str {
    CHARACTER_ASSET_KINDS
        .iter()
        .find(|(key, _)| *key == kind)
        .map(|(_, label)| *label)
        .unwrap_or("其他参考")
}

/// `data/character_assets/<id>/manifest.json` 里的一条资产记录。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct CharacterAssetMeta {
    pub id: String,
    /// `portrait` / `turnaround` / `expression` / `other`。
    pub kind: String,
    /// 用户可改的展示名；为空时前端按分类显示默认名。
    pub label: String,
    /// 图片字节数，用于列表展示与大小校验。
    pub bytes: u64,
    pub updated_at_ms: u64,
}
