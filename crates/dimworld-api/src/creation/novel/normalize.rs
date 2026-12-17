//! 小说整本生成后的规范化、补全与质量检查。

use super::book::{array_field, string_field, string_list};
use super::*;

#[path = "normalize/draft.rs"]
mod draft;
#[path = "normalize/messages.rs"]
mod messages;
#[path = "normalize/pipeline.rs"]
mod pipeline;
#[path = "normalize/value.rs"]
mod value;

pub(crate) use draft::*;
pub(crate) use messages::*;
pub(crate) use pipeline::*;
pub(crate) use value::*;
