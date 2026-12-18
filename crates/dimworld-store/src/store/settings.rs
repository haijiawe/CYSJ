//! 快捷回复、正则、Persona、全局变量、预设与世界书存储。

use crate::*;

impl Store {
    // ---------- 快捷回复与正则规则 ----------

    pub fn load_quick_replies(&self) -> Result<Vec<QuickReply>, StoreError> {
        let path = self.quick_replies_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
    }

    pub fn save_quick_replies(&self, items: &[QuickReply]) -> Result<(), StoreError> {
        atomic_write(
            &self.quick_replies_path(),
            &serde_json::to_vec_pretty(items)?,
        )
    }

    pub fn load_regex_rules(&self) -> Result<Vec<RegexRule>, StoreError> {
        let path = self.regex_rules_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
    }

    pub fn save_regex_rules(&self, items: &[RegexRule]) -> Result<(), StoreError> {
        atomic_write(&self.regex_rules_path(), &serde_json::to_vec_pretty(items)?)
    }

    // ---------- Persona ----------

    pub fn load_personas(&self) -> Result<Vec<Persona>, StoreError> {
        let path = self.personas_path();
        if !path.exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
    }

    pub fn save_personas(&self, items: &[Persona]) -> Result<(), StoreError> {
        atomic_write(&self.personas_path(), &serde_json::to_vec_pretty(items)?)
    }

    // ---------- 全局变量 ----------

    pub fn load_global_variables(&self) -> Result<BTreeMap<String, Value>, StoreError> {
        let path = self.variables_path();
        match fs::read_to_string(&path) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn save_global_variables(
        &self,
        variables: &BTreeMap<String, Value>,
    ) -> Result<(), StoreError> {
        let path = self.variables_path();
        let bytes = serde_json::to_vec_pretty(variables)?;
        // 变量多半没变（普通对话没有变量宏），每轮都重写只会制造无谓的
        // rename 窗口和磁盘写；内容相同直接跳过。
        if fs::read(&path).is_ok_and(|existing| existing == bytes) {
            return Ok(());
        }
        atomic_write(&path, &bytes)
    }

    pub fn load_variable_store(&self, chat: &ChatFile) -> Result<VariableStore, StoreError> {
        Ok(VariableStore {
            chat: chat.variables(),
            global: self.load_global_variables()?,
        })
    }

    // ---------- 世界书 ----------

    pub fn load_world(&self, name: &str) -> Result<WorldInfoBook, StoreError> {
        let path = self.worlds_dir().join(format!("{}.json", safe_id(name)));
        if !path.exists() {
            return Ok(WorldInfoBook::default());
        }
        let text = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&text)?)
    }

    pub fn save_world(&self, name: &str, book: &WorldInfoBook) -> Result<(), StoreError> {
        let json = serde_json::to_vec_pretty(book)?;
        atomic_write(
            &self.worlds_dir().join(format!("{}.json", safe_id(name))),
            &json,
        )
    }

    pub fn world_exists(&self, name: &str) -> bool {
        self.worlds_dir()
            .join(format!("{}.json", safe_id(name)))
            .exists()
    }

    pub fn delete_world(&self, name: &str) -> Result<(), StoreError> {
        let path = self.worlds_dir().join(format!("{}.json", safe_id(name)));
        if !path.exists() {
            return Err(StoreError::NotFound(format!("世界书 {name}")));
        }
        fs::remove_file(path)?;
        Ok(())
    }
}
