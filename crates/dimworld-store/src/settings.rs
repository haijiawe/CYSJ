    }

    pub fn delete_world(&self, name: &str) -> Result<(), StoreError> {
        let _guard = self.lock_chat_write()?;
        let path = self.worlds_dir().join(format!("{}.json", safe_id(name)));
        if !path.exists() {
            return Err(StoreError::NotFound(format!("世界书 {name}")));
        }
        fs::remove_file(path)?;
        Ok(())
    }
}

}
