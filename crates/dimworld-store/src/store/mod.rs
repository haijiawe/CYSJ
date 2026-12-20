//! `Store` 的按领域拆分实现：布局、角色、聊天、群聊、备份、记忆与设置。
//!
//! 所有方法仍是 `Store` 的固有方法，拆分只影响阅读路径，不改变对外 API。

mod actors;
mod backups;
mod branches;
mod character_assets;
mod characters;
mod chats;
mod groups;
mod layout;
mod memory;
mod novels;
pub use memory::MemoryVectorEntry;
mod settings;
mod usage;
