//! 群聊：群定义、成员、群会话、开场白，以及多角色轮流发言的生成。

use super::*;
use crate::messages::{
    ChatPageQuery, ChatPageResponse, MessageWriteResponse, apply_message_edit_regex,
};

#[path = "groups/chat_handlers.rs"]
mod chat_handlers;
#[path = "groups/commit.rs"]
mod commit;
#[path = "groups/generate.rs"]
mod generate;
#[path = "groups/handlers.rs"]
mod handlers;
#[path = "groups/impersonate.rs"]
mod impersonate;
#[path = "groups/messages.rs"]
mod messages;
#[path = "groups/opening.rs"]
mod opening;
#[path = "groups/turn.rs"]
mod turn;

pub(crate) use chat_handlers::{
    delete_group_chat, get_group_chat_settings, rename_group_chat, save_group_chat,
    save_group_chat_settings,
};
pub(crate) use generate::{generate_group, group_context_preview};
pub(crate) use handlers::{
    create_group, create_group_chat, delete_group, get_group, get_group_chat, import_group,
    list_group_chats, list_group_greetings, list_groups, update_group,
};
#[cfg(test)]
use impersonate::select_group_impersonate_index;
pub(crate) use messages::{delete_group_message, rollback_group_chat, update_group_message};
pub(crate) use opening::backfill_group_speakers;
pub(crate) use turn::{GroupGenerateRequest, resolve_group_turn};

#[cfg(test)]
mod tests {
    use super::select_group_impersonate_index;

    #[test]
    fn impersonate_member_selection_covers_members_and_handles_zero() {
        assert_eq!(select_group_impersonate_index(0, 42), 0);
        assert_eq!(select_group_impersonate_index(2, 0), 0);
        assert_eq!(select_group_impersonate_index(2, 1), 1);
        assert_eq!(select_group_impersonate_index(2, 2), 0);
        assert_eq!(select_group_impersonate_index(3, 5), 2);
    }
}
