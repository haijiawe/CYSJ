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

fn env_any(keys: &[&str], fallback: &str) -> String {
    keys.iter()
        .find_map(|key| {
            std::env::var(key)
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| fallback.to_string())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let api_base = env_any(
        &["OPENAI_BASE_URL", "DIMWORLD_API_BASE"],
        "https://api.openai.com/v1",
    );
    let api_key = env_any(&["OPENAI_API_KEY", "DIMWORLD_API_KEY"], "");
    let model = env_any(&["DIMWORLD_MODEL", "dimworld_MODEL"], "gpt-4o-mini");
    let data_dir = env_any(&["DIMWORLD_DATA_DIR", "dimworld_DATA_DIR"], "./data");
    let web_dir = env_any(&["DIMWORLD_WEB_DIR", "dimworld_WEB_DIR"], "./web");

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
