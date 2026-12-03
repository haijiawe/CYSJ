//! 只依赖 `dimworld-sdk` 一条，就把完整运行时放进别的项目。
//!
//! ```powershell
//! cd E:\GitHub\dimworld
//! cargo run -p host-sdk-example
//! # http://127.0.0.1:18002/
//! ```
//!
//! 不想起独立服务时，把 `serve` 换成 `router()`：
//! `let app = axum::Router::new().nest("/Dimworld", Dimworld.router());`

use std::error::Error;

use dimworld_sdk::{DimworldBuilder, tokio};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let api_base = std::env::var("OPENAI_BASE_URL")
        .unwrap_or_else(|_| "https://api.openai.com/v1".to_string());
    let api_key = std::env::var("OPENAI_API_KEY").unwrap_or_default();
    let model = std::env::var("dimworld_MODEL").unwrap_or_else(|_| "gpt-4o-mini".to_string());
    let data_dir = std::env::var("dimworld_DATA_DIR").unwrap_or_else(|_| "./data".to_string());
    let web_dir = std::env::var("dimworld_WEB_DIR").unwrap_or_else(|_| "./web".to_string());

    let dimworld = DimworldBuilder::new(data_dir)
        .provider("openai", api_base, api_key)
        .model_name(model)
        .web_dir(web_dir)
        .daily_token_limit(1_000_000)
        .build()?;

    println!("dimworld-sdk: http://127.0.0.1:18002/");
    dimworld.serve("127.0.0.1:18002").await?;
    Ok(())
}
