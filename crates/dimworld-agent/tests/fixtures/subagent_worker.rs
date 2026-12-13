//! 跨进程子代理后端的测试 worker：一行请求 JSON 进、一行响应 JSON 出。
//! 不接模型，只证明「第二个进程真的被启动、协议真的通了」。

use std::io::Read;

fn main() {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        std::process::exit(2);
    }
    let line = input
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("");
    let request: serde_json::Value = match serde_json::from_str(line) {
        Ok(value) => value,
        Err(error) => {
            println!(
                "{}",
                serde_json::json!({"v": 1, "ok": false, "error": format!("bad request: {error}")})
            );
            return;
        }
    };
    let prompt = request["prompt"].as_str().unwrap_or("");
    let child_id = request["child_id"].as_str().unwrap_or("process-child");
    let structured = if request.get("schema").is_some_and(|value| value.is_object()) {
        serde_json::json!({"city": "宿州", "ok": true})
    } else {
        serde_json::Value::Null
    };
    let response = if prompt.contains("失败") {
        serde_json::json!({
            "v": 1,
            "ok": false,
            "child_id": child_id,
            "error": "worker 被要求失败",
        })
    } else {
        serde_json::json!({
            "v": 1,
            "ok": true,
            "child_id": child_id,
            "answer": format!("第二进程: {prompt}"),
            "steps": 1,
            "tool_calls": 0,
            "structured": structured,
        })
    };
    println!("{response}");
}
