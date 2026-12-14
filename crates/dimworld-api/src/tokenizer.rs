//! token 估算的落盘校准。
//!
//! `estimate` 是字符规则，对非 OpenAI 模型没有真实 tokenizer 可用（DeepSeek、
//! Qwen 这些编码没有可嵌入的公开 BPE 表）。上游每次返回的 `usage.prompt_tokens`
//! 是唯一可信的"实测"来源：拿它除以我们自己的估算值，得到一个乘子，EWMA 收住
//! 抖动，落盘后下次启动生效。乘子只作用于 `TokenizerKind::Estimate`。
//!
//! 这里刻意不宣称"精确"：`/api/server` 的 `tokenizer_exact` 仍然照实报 false，
//! 新增的只是"估算偏差已被量出来"。

use std::sync::Mutex;

use dimworld_core::Engine;
use dimworld_prompt::{CALIBRATION_FILE, TokenizerCalibration};

/// 校准文件的读-改-写必须串行，否则并发生成会互相覆盖样本。
static CALIBRATION_LOCK: Mutex<()> = Mutex::new(());

fn path(engine: &Engine) -> std::path::PathBuf {
    engine.store.root().join(CALIBRATION_FILE)
}

/// 读当前模型对应的校准；模型不符或文件损坏都退回 1.0。
pub fn load(engine: &Engine) -> TokenizerCalibration {
    let model = engine.config.model.as_str();
    let Ok(raw) = std::fs::read_to_string(path(engine)) else {
        return TokenizerCalibration::for_model(model);
    };
    match serde_json::from_str::<TokenizerCalibration>(&raw) {
        Ok(calibration) if calibration.model == model => calibration,
        _ => TokenizerCalibration::for_model(model),
    }
}

fn save(engine: &Engine, calibration: &TokenizerCalibration) -> std::io::Result<()> {
    let target = path(engine);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let body = serde_json::to_string_pretty(calibration).unwrap_or_else(|_| "{}".to_string());
    // 先写临时文件再改名，避免半截 JSON 被下一次启动读到。
    let temp = target.with_extension("json.tmp");
    std::fs::write(&temp, body)?;
    std::fs::rename(&temp, &target)
}

/// 记一轮真实 usage。`estimated` 是本轮 prompt 的估算值，`actual` 来自上游。
/// 调用方负责放到 blocking 池里跑（这里是同步文件 IO）。
pub fn observe(engine: &Engine, estimated: usize, actual: usize) {
    if estimated == 0 || actual == 0 {
        return;
    }
    let guard = CALIBRATION_LOCK.lock();
    let _guard = guard.unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut calibration = load(engine);
    if !calibration.observe(estimated, actual) {
        return;
    }
    if let Err(err) = save(engine, &calibration) {
        tracing::warn!(%err, path = %path(engine).display(), "token 校准落盘失败");
        return;
    }
    tracing::debug!(
        scale = calibration.scale,
        samples = calibration.samples,
        estimated,
        actual,
        "token 估算乘子已更新"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_file_round_trip() {
        let dir = std::env::temp_dir().join(format!(
            "dimworld-cal-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let target = dir.join(CALIBRATION_FILE);

        let mut calibration = TokenizerCalibration::for_model("deepseek-v4.1-flash");
        assert!(calibration.observe(1000, 1300));
        let body = serde_json::to_string_pretty(&calibration).expect("序列化");
        std::fs::write(&target, body).expect("写文件");

        let raw = std::fs::read_to_string(&target).expect("读文件");
        let loaded: TokenizerCalibration = serde_json::from_str(&raw).expect("反序列化");
        assert_eq!(loaded.model, "deepseek-v4.1-flash");
        assert!((loaded.scale() - 1.3).abs() < 0.01);
        assert_eq!(loaded.samples, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn observe_rejects_noisy_samples() {
        let mut calibration = TokenizerCalibration::for_model("m");
        assert!(!calibration.observe(10, 40), "样本太短不该参与校准");
        assert!(!calibration.observe(1000, 0), "没有实测值不该参与校准");
        assert_eq!(calibration.samples, 0);
        assert_eq!(calibration.scale(), 1.0);
    }

    #[test]
    fn observe_clamps_outliers_and_converges() {
        let mut calibration = TokenizerCalibration::for_model("m");
        // 单次畸高样本被夹到 2.0，不会把预算一次放大到天上。
        assert!(calibration.observe(1000, 9000));
        assert!(calibration.scale() <= 2.0);
        for _ in 0..40 {
            calibration.observe(1000, 1300);
        }
        assert!(
            (calibration.scale() - 1.3).abs() < 0.05,
            "多次同向样本应收敛到 1.3，实际 {}",
            calibration.scale()
        );
    }
}
