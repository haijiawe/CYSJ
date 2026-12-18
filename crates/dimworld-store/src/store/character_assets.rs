//! 角色立绘资产存储：`data/character_assets/<角色 id>/manifest.json` + PNG 文件。
//!
//! 和角色主头像分开：主头像只给聊天/列表用一张小图，这里保存主立绘、三视图、
//! 表情差分等创作参考图，允许同一分类上传多张。

use crate::*;
use dimworld_domain::{CharacterAssetMeta, is_character_asset_kind};

impl Store {
    pub fn character_asset_dir(&self, id: &str) -> PathBuf {
        self.character_assets_dir().join(safe_id(id))
    }

    fn character_asset_manifest_path(&self, id: &str) -> PathBuf {
        self.character_asset_dir(id).join("manifest.json")
    }

    fn character_asset_path(&self, id: &str, asset_id: &str) -> PathBuf {
        self.character_asset_dir(id)
            .join(format!("{}.png", safe_id(asset_id)))
    }

    fn load_character_asset_manifest(
        &self,
        id: &str,
    ) -> Result<Vec<CharacterAssetMeta>, StoreError> {
        let path = self.character_asset_manifest_path(id);
        if !path.exists() {
            return Ok(Vec::new());
        }
        let text = fs::read_to_string(path)?;
        let mut items: Vec<CharacterAssetMeta> = serde_json::from_str(&text)?;
        let dir = self.character_asset_dir(id);
        items.retain(|item| {
            let asset_id = safe_id(&item.id);
            !asset_id.is_empty() && dir.join(format!("{asset_id}.png")).exists()
        });
        Ok(items)
    }

    fn write_character_asset_manifest(
        &self,
        id: &str,
        items: &[CharacterAssetMeta],
    ) -> Result<(), StoreError> {
        let dir = self.character_asset_dir(id);
        fs::create_dir_all(&dir)?;
        let json = serde_json::to_vec_pretty(items)?;
        atomic_write(&dir.join("manifest.json"), &json)
    }

    pub fn list_character_assets(&self, id: &str) -> Result<Vec<CharacterAssetMeta>, StoreError> {
        let mut items = self.load_character_asset_manifest(id)?;
        items.sort_by_key(|item| {
            (
                character_asset_sort_order(&item.kind),
                item.updated_at_ms,
                item.id.clone(),
            )
        });
        Ok(items)
    }

    pub fn save_character_asset(
        &self,
        id: &str,
        kind: &str,
        label: &str,
        bytes: &[u8],
    ) -> Result<CharacterAssetMeta, StoreError> {
        if !is_character_asset_kind(kind) {
            return Err(StoreError::Card(format!("未知的立绘分类: {kind}")));
        }
        if bytes.len() < 8 || !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
        {
            return Err(StoreError::Card("立绘必须是 PNG 图片".into()));
        }
        let id = safe_id(id);
        if id.is_empty() {
            return Err(StoreError::NotFound("角色 id 为空".into()));
        }
        // 角色不存在时不要留下无主资产目录。
        self.load_character(&id)?;

        let dir = self.character_asset_dir(&id);
        fs::create_dir_all(&dir)?;
        let mut items = self.load_character_asset_manifest(&id)?;
        let asset_id = Uuid::new_v4().to_string();
        let meta = CharacterAssetMeta {
            id: asset_id.clone(),
            kind: kind.to_string(),
            label: label.trim().to_string(),
            bytes: bytes.len() as u64,
            updated_at_ms: current_time_ms(),
        };
        atomic_write(&self.character_asset_path(&id, &asset_id), bytes)?;
        items.push(meta.clone());
        self.write_character_asset_manifest(&id, &items)?;
        Ok(meta)
    }

    pub fn read_character_asset(&self, id: &str, asset_id: &str) -> Result<Vec<u8>, StoreError> {
        let id = safe_id(id);
        let asset_id = safe_id(asset_id);
        let items = self.load_character_asset_manifest(&id)?;
        if !items.iter().any(|item| item.id == asset_id) {
            return Err(StoreError::NotFound(format!("立绘资产 {asset_id}")));
        }
        let path = self.character_asset_path(&id, &asset_id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("立绘资产 {asset_id}")));
        }
        Ok(fs::read(path)?)
    }

    pub fn delete_character_asset(&self, id: &str, asset_id: &str) -> Result<(), StoreError> {
        let id = safe_id(id);
        let asset_id = safe_id(asset_id);
        let mut items = self.load_character_asset_manifest(&id)?;
        let before = items.len();
        items.retain(|item| item.id != asset_id);
        if items.len() == before {
            return Err(StoreError::NotFound(format!("立绘资产 {asset_id}")));
        }
        let path = self.character_asset_path(&id, &asset_id);
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        }
        self.write_character_asset_manifest(&id, &items)
    }

    /// 删除角色卡时一并清掉立绘资产目录（与头像、actor 侧车保持一致）。
    pub fn delete_all_character_assets(&self, id: &str) -> Result<(), StoreError> {
        let dir = self.character_asset_dir(id);
        match fs::remove_dir_all(dir) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }
}

fn character_asset_sort_order(kind: &str) -> usize {
    match kind {
        "portrait" => 0,
        "turnaround" => 1,
        "expression" => 2,
        _ => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dimworld_domain::CharacterCard;

    fn temp_store() -> (PathBuf, Store) {
        let root = std::env::temp_dir().join(format!("dimworld-assets-{}", Uuid::new_v4()));
        let store = Store::new(&root).unwrap();
        store
            .save_character_json(&CharacterCard {
                id: "hero".into(),
                name: "主角".into(),
                ..Default::default()
            })
            .unwrap();
        (root, store)
    }

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];

    #[test]
    fn character_assets_round_trip_and_sort_by_kind() {
        let (root, store) = temp_store();
        let first = store
            .save_character_asset("hero", "expression", "微笑", PNG)
            .unwrap();
        let second = store
            .save_character_asset("hero", "portrait", "主立绘", PNG)
            .unwrap();
        let listed = store.list_character_assets("hero").unwrap();
        assert_eq!(listed.len(), 2);
        // portrait 排在 expression 前，供列表与主视觉优先读取。
        assert_eq!(listed[0].id, second.id);
        assert_eq!(listed[0].label, "主立绘");
        assert_eq!(store.read_character_asset("hero", &first.id).unwrap(), PNG);
        store.delete_character_asset("hero", &first.id).unwrap();
        let after = store.list_character_assets("hero").unwrap();
        assert_eq!(after.len(), 1);
        assert!(store.read_character_asset("hero", &first.id).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn character_assets_reject_bad_input_and_cleanup_with_character() {
        let (root, store) = temp_store();
        assert!(
            store
                .save_character_asset("hero", "portrait", "坏图", b"not png")
                .is_err()
        );
        assert!(
            store
                .save_character_asset("hero", "unknown", "分类", PNG)
                .is_err()
        );
        store
            .save_character_asset("hero", "turnaround", "三视图", PNG)
            .unwrap();
        assert!(store.character_asset_dir("hero").exists());
        store.delete_character("hero").unwrap();
        assert!(!store.character_asset_dir("hero").exists());
        let _ = fs::remove_dir_all(&root);
    }
}
