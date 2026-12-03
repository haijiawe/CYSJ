
    /// 导出成 PNG 角色卡（1x1 头像 + chara 块）。
    pub fn export_character_png(&self, id: &str) -> Result<Vec<u8>, StoreError> {
        let card = self.load_character(id)?;
        let json = serde_json::to_string(&card.to_card_json())?;
        write_card_png(&json, 1)
    }

    /// 删除角色卡文件；聊天记录保留在 `chats/<id>`，便于误删后恢复。
    pub fn delete_character(&self, id: &str) -> Result<(), StoreError> {
        let _guard = self.lock_chat_write()?;
        let id = safe_id(id);
        let mut removed = false;
        for ext in ["png", "json"] {
            let path = self.characters_dir().join(format!("{id}.{ext}"));
            if path.exists() {
                fs::remove_file(path)?;
                removed = true;
            }
        }
        if removed {
            self.touch_search_index();
            Ok(())
        } else {
            Err(StoreError::NotFound(format!("角色卡 {id}")))
        }
    }
}
