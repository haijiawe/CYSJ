//! 小说原文索引与小说项目存储。

use crate::*;

impl Store {
    /// 小说项目/草稿与章节记录；一个项目一个 JSON，不把整本书塞进世界书。
    pub fn novel_projects_dir(&self) -> PathBuf {
        self.root.join("novel_projects")
    }

    /// 小说章节原文索引：按内容哈希存正文与元信息，供整本拆章和全文检索。
    pub fn novel_sources_dir(&self) -> PathBuf {
        self.root.join("novel_sources")
    }

    fn novel_source_paths(&self, hash: &str) -> (PathBuf, PathBuf) {
        let safe = safe_id(hash);
        let dir = self.novel_sources_dir();
        (
            dir.join(format!("{safe}.txt")),
            dir.join(format!("{safe}.json")),
        )
    }

    pub fn save_novel_source(
        &self,
        hash: &str,
        meta: &Value,
        text: &str,
    ) -> Result<(), StoreError> {
        let hash = safe_id(hash);
        if hash.is_empty() || !hash.chars().all(|ch| ch.is_ascii_hexdigit()) {
            return Err(StoreError::Conflict("小说原文哈希无效".into()));
        }
        let (text_path, meta_path) = self.novel_source_paths(&hash);
        let mut meta = meta.clone();
        if let Some(object) = meta.as_object_mut() {
            object.insert("hash".into(), Value::String(hash.clone()));
            object.insert("chars".into(), serde_json::json!(text.chars().count()));
        }
        atomic_write(&text_path, text.as_bytes())?;
        atomic_write(&meta_path, &serde_json::to_vec_pretty(&meta)?)
    }

    pub fn load_novel_source(&self, hash: &str) -> Result<Value, StoreError> {
        let (text_path, meta_path) = self.novel_source_paths(hash);
        if !text_path.exists() || !meta_path.exists() {
            return Err(StoreError::NotFound(format!("小说原文 {hash}")));
        }
        let meta = fs::read_to_string(meta_path)?;
        let mut value: Value = serde_json::from_str(&meta)?;
        let text = fs::read_to_string(text_path)?;
        value["content"] = Value::String(text);
        Ok(value)
    }

    /// 只列出元信息（不读正文），全文搜索时再按需打开 `.txt`。
    pub fn list_novel_sources(&self) -> Result<Vec<Value>, StoreError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.novel_sources_dir())? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let text = fs::read_to_string(&path)?;
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                out.push(value);
            }
        }
        out.sort_by(|a, b| {
            b.get("indexed_at_ms")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .cmp(&a.get("indexed_at_ms").and_then(Value::as_u64).unwrap_or(0))
        });
        Ok(out)
    }

    pub fn read_novel_source_text(&self, hash: &str) -> Result<String, StoreError> {
        let (text_path, _) = self.novel_source_paths(hash);
        if !text_path.exists() {
            return Err(StoreError::NotFound(format!("小说原文 {hash}")));
        }
        Ok(fs::read_to_string(text_path)?)
    }

    // ---------- 小说项目 ----------

    fn novel_project_path(&self, id: &str) -> PathBuf {
        self.novel_projects_dir()
            .join(format!("{}.json", safe_id(id)))
    }

    pub fn save_novel_project(&self, id: &str, project: &Value) -> Result<(), StoreError> {
        if safe_id(id).trim().is_empty() {
            return Err(StoreError::Conflict("小说项目 id 不能为空".into()));
        }
        let json = serde_json::to_vec_pretty(project)?;
        atomic_write(&self.novel_project_path(id), &json)
    }

    pub fn load_novel_project(&self, id: &str) -> Result<Value, StoreError> {
        let path = self.novel_project_path(id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("小说项目 {id}")));
        }
        let text = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn list_novel_projects(&self) -> Result<Vec<Value>, StoreError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.novel_projects_dir())? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let text = fs::read_to_string(&path)?;
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                out.push(value);
            }
        }
        out.sort_by(|a, b| {
            b.get("updated_at_ms")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .cmp(&a.get("updated_at_ms").and_then(Value::as_u64).unwrap_or(0))
        });
        Ok(out)
    }

    pub fn delete_novel_project(&self, id: &str) -> Result<(), StoreError> {
        let path = self.novel_project_path(id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("小说项目 {id}")));
        }
        fs::remove_file(path)?;
        Ok(())
    }
}
