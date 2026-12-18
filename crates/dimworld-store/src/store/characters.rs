//! 角色卡与头像存储。

use crate::*;

impl Store {
    pub fn characters_dir(&self) -> PathBuf {
        self.root.join("characters")
    }

    /// 用户上传的角色主头像与角色卡 PNG 分开存：角色卡 PNG 里还有 `chara`/`ccv3`
    /// 元数据，直接覆盖会丢卡；独立文件也让“换图”不影响角色数据。
    pub fn character_avatar_path(&self, id: &str) -> PathBuf {
        self.characters_dir()
            .join(format!("{}.avatar.png", safe_id(id)))
    }

    pub fn has_character_avatar(&self, id: &str) -> bool {
        self.character_avatar_path(id).exists()
            || self
                .characters_dir()
                .join(format!("{}.png", safe_id(id)))
                .exists()
    }

    /// 只统计用户上传的侧车头像；角色卡 PNG 是默认头像，不算“自定义”。
    pub fn has_custom_character_avatar(&self, id: &str) -> bool {
        self.character_avatar_path(id).exists()
    }

    pub fn save_character_avatar(&self, id: &str, bytes: &[u8]) -> Result<(), StoreError> {
        if bytes.len() < 8 || !bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a])
        {
            return Err(StoreError::Card("头像必须是 PNG 图片".into()));
        }
        let id = safe_id(id);
        if id.is_empty() {
            return Err(StoreError::NotFound("角色 id 为空".into()));
        }
        self.load_character(&id)?;
        atomic_write(&self.character_avatar_path(&id), bytes)
    }

    pub fn delete_character_avatar(&self, id: &str) -> Result<(), StoreError> {
        let path = self.character_avatar_path(id);
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    // ---------- 角色卡 ----------

    pub fn list_characters(&self) -> Result<Vec<CharacterCard>, StoreError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.characters_dir())? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if ext != "png" && ext != "json" {
                continue;
            }
            // 旧版本的表情差分文件也放在 characters/ 下；它不是角色卡，
            // 不排除会把“白石凛.expressions”解析成一张 Unnamed 角色卡。
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".expressions.json"))
            {
                continue;
            }
            if let Ok(card) = self.load_character_path(&path) {
                out.push(card);
            }
        }
        out.sort_by_key(|a| a.name.to_lowercase());
        Ok(out)
    }

    pub fn load_character(&self, id: &str) -> Result<CharacterCard, StoreError> {
        let png = self.characters_dir().join(format!("{}.png", safe_id(id)));
        if let Some(bytes) = read_optional(&png)? {
            return card_from_bytes(&png, &bytes);
        }
        let json = self.characters_dir().join(format!("{}.json", safe_id(id)));
        if let Some(bytes) = read_optional(&json)? {
            return card_from_bytes(&json, &bytes);
        }
        Err(StoreError::NotFound(format!("角色卡 {id}")))
    }

    fn load_character_path(&self, path: &Path) -> Result<CharacterCard, StoreError> {
        let bytes = fs::read(path)?;
        card_from_bytes(path, &bytes)
    }

    /// 导入 PNG 角色卡；`id_hint` 为空时按名字生成文件名。
    pub fn import_png(
        &self,
        bytes: &[u8],
        id_hint: Option<&str>,
    ) -> Result<CharacterCard, StoreError> {
        let value = read_card_json(bytes)?;
        let mut card = CharacterCard::from_card_json(&value);
        let id = id_hint
            .map(safe_id)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let from_name = safe_id(&card.name);
                if from_name.is_empty() {
                    Uuid::new_v4().to_string()
                } else {
                    from_name
                }
            });
        fs::write(self.characters_dir().join(format!("{id}.png")), bytes)?;
        // 新导入的卡自带头像；旧的自定义头像不能盖住它。
        let _ = fs::remove_file(self.character_avatar_path(&id));
        card.id = id;
        Ok(card)
    }

    pub fn save_character_json(&self, card: &CharacterCard) -> Result<CharacterCard, StoreError> {
        let creating = card.id.trim().is_empty();
        let id = if creating {
            let from_name = safe_id(&card.name);
            if from_name.is_empty() {
                Uuid::new_v4().to_string()
            } else {
                from_name
            }
        } else {
            safe_id(&card.id)
        };
        // 新建时 ID 由名字派生，而 safe_id 会丢掉符号：「阿澈❤」和「阿澈!」都落到
        // 「阿澈」。不拦的话第二个角色会直接覆盖第一个的文件，用户只看到角色莫名
        // 换了人。改名（card.id 非空）不在此列，那是用户明确指定目标。
        if creating {
            let png = self.characters_dir().join(format!("{id}.png"));
            let json = self.characters_dir().join(format!("{id}.json"));
            if png.exists() || json.exists() {
                let who = self.load_character(&id).map(|c| c.name).unwrap_or_default();
                return Err(StoreError::Conflict(if who.is_empty() {
                    format!("角色「{id}」已存在，换一个名字再建")
                } else {
                    format!(
                        "角色「{who}」已占用 ID「{id}」，名称里的符号落盘时会被去掉，换一个名字再建"
                    )
                }));
            }
        }
        let mut saved = card.clone();
        saved.id = id.clone();
        let json = serde_json::to_vec_pretty(&saved.to_card_json())?;
        let png = self.characters_dir().join(format!("{id}.png"));
        if png.exists() {
            // 已有头像卡：只换 chara 块，保留像素头像。
            let bytes = fs::read(&png)?;
            let updated = update_card_json(&bytes, &serde_json::to_string(&saved.to_card_json())?)?;
            atomic_write(&png, &updated)?;
        } else {
            atomic_write(&self.characters_dir().join(format!("{id}.json")), &json)?;
        }
        Ok(saved)
    }

    /// 导出成 PNG 角色卡（自定义头像 + chara 块；没有头像时用 1x1 占位）。
    pub fn export_character_png(&self, id: &str) -> Result<Vec<u8>, StoreError> {
        let card = self.load_character(id)?;
        let json = serde_json::to_string(&card.to_card_json())?;
        let avatar = self.character_avatar_path(id);
        if avatar.exists() {
            let bytes = fs::read(avatar)?;
            return update_card_json(&bytes, &json);
        }
        // 没有自定义头像时，角色卡自带的 PNG 才是用户看到的头像；直接从它
        // 复制一份并重写 `chara` 块，不能退回 1x1 占位把原图丢掉。
        let card_png = self.characters_dir().join(format!("{}.png", safe_id(id)));
        if card_png.exists() {
            let bytes = fs::read(card_png)?;
            return update_card_json(&bytes, &json);
        }
        write_card_png(&json, 1)
    }

    /// 删除角色卡文件；聊天记录保留在 `chats/<id>`，便于误删后恢复。
    pub fn delete_character(&self, id: &str) -> Result<(), StoreError> {
        let id = safe_id(id);
        let mut removed = false;
        for ext in ["png", "json"] {
            let path = self.characters_dir().join(format!("{id}.{ext}"));
            if path.exists() {
                fs::remove_file(path)?;
                removed = true;
            }
        }
        let avatar = self.character_avatar_path(&id);
        if avatar.exists() {
            fs::remove_file(avatar)?;
            removed = true;
        }
        if removed {
            self.delete_all_character_assets(&id)?;
            Ok(())
        } else {
            Err(StoreError::NotFound(format!("角色卡 {id}")))
        }
    }
}
