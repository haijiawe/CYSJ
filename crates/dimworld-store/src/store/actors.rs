//! 角色扮演 Actor sidecar 存储。

use crate::*;

impl Store {
    // ---------- actor sidecar ----------

    pub fn actor_path(&self, actor_id: &str) -> PathBuf {
        self.actors_dir()
            .join(format!("{}.json", safe_id(actor_id)))
    }

    pub fn load_actor(&self, actor_id: &str) -> Result<ActorProfile, StoreError> {
        let path = self.actor_path(actor_id);
        if !path.exists() {
            return Err(StoreError::NotFound(format!("actor {actor_id}")));
        }
        let text = fs::read_to_string(path)?;
        let mut profile: ActorProfile = serde_json::from_str(&text)?;
        profile.id = actor_id.to_string();
        restrict_actor_memory_policy(&mut profile);
        Ok(profile)
    }

    pub fn save_actor(&self, profile: &ActorProfile) -> Result<ActorProfile, StoreError> {
        let id = if profile.id.trim().is_empty() {
            let from_name = safe_id(&profile.display_name);
            if from_name.is_empty() {
                Uuid::new_v4().to_string()
            } else {
                from_name
            }
        } else {
            let clean = safe_id(&profile.id);
            if clean.is_empty() {
                return Err(StoreError::Conflict("actor ID 清洗后为空".into()));
            }
            clean
        };
        let mut saved = profile.clone();
        saved.id = id;
        restrict_actor_memory_policy(&mut saved);
        atomic_write(
            &self.actor_path(&saved.id),
            &serde_json::to_vec_pretty(&saved)?,
        )?;
        Ok(saved)
    }

    pub fn list_actors(&self) -> Result<Vec<ActorProfile>, StoreError> {
        let mut out = Vec::new();
        for entry in fs::read_dir(self.actors_dir())? {
            let path = entry?.path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
                && let Ok(text) = fs::read_to_string(&path)
                && let Ok(mut profile) = serde_json::from_str::<ActorProfile>(&text)
            {
                if profile.id.trim().is_empty() {
                    profile.id = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default()
                        .to_string();
                }
                restrict_actor_memory_policy(&mut profile);
                out.push(profile);
            }
        }
        out.sort_by(|a, b| {
            a.display_name
                .to_lowercase()
                .cmp(&b.display_name.to_lowercase())
        });
        Ok(out)
    }
}
