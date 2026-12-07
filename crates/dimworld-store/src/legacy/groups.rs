        let vector = self
            .vectors_dir()
            .join(safe_id(&format!("group-{group_id}")))
            .join(format!("{}.json", safe_id(chat_id)));
        if vector.exists() {
            let _ = fs::remove_file(vector);
        }
        self.touch_search_index();
        Ok(())
    }

    // ---------- token 用量 ----------

    /// 追加一条用量记录。文件只追加不重写；进程内互斥避免多路流式生成
    /// 同时写同一行时交叉。跨进程仍建议只跑一个 Troupe 服务实例。
}
