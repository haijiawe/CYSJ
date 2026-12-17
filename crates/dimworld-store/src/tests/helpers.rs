//! 消息库模式测试辅助。

use super::*;

/// 打开消息库模式的 Store：数据根 + `<root>/messages.db`。
pub(super) fn store_with_db(root: &std::path::Path) -> Store {
    let db = Arc::new(MessageDb::open(root.join("messages.db")).unwrap());
    Store::with_messages_db(root, db).unwrap()
}
