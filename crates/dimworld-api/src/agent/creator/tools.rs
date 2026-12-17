//! 创作工具集合装配。

use super::*;
use super::{
    chapter_patch::ChapterPatchTool, chapter_read::ChapterReadTool, character::CharacterPatchTool,
    memory::MemoryConsolidateTool, outline::OutlinePatchTool, search::RagSearchTool,
    story_check::StoryCheckTool, worldbook::WorldbookPatchTool,
};
use std::sync::Arc;

pub(crate) fn creator_tools(store: Store, default_world: String) -> Vec<Arc<dyn Tool>> {
    vec![
        Arc::new(WorldbookPatchTool {
            store: store.clone(),
            default_world: default_world.clone(),
        }),
        Arc::new(CharacterPatchTool {
            store: store.clone(),
        }),
        Arc::new(StoryCheckTool {
            store: store.clone(),
            default_world: default_world.clone(),
        }),
        Arc::new(RagSearchTool {
            store: store.clone(),
            default_world,
        }),
        Arc::new(MemoryConsolidateTool {
            store: store.clone(),
        }),
        Arc::new(ChapterReadTool {
            store: store.clone(),
        }),
        Arc::new(ChapterPatchTool {
            store: store.clone(),
        }),
        Arc::new(OutlinePatchTool { store }),
    ]
}
