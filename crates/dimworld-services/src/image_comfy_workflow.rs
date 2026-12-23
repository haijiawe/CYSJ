//! ComfyUI 模型探测、尺寸换算与工作流模板填充。

use super::*;

pub(crate) async fn detect_comfy_checkpoint(
    client: &reqwest::Client,
    base_url: &str,
) -> Result<String, ServiceError> {
    let response = client
        .get(format!("{base_url}/object_info/CheckpointLoaderSimple"))
        .send()
        .await?;
    if !response.status().is_success() {
        let status = response.status().as_u16();
        let text = response.text().await.unwrap_or_default();
        return Err(ServiceError::Upstream(status, truncate(&text, 400)));
    }
    let value: Value = response.json().await?;
    let list = value
        .pointer("/CheckpointLoaderSimple/input/required/ckpt_name/0")
        .and_then(Value::as_array)
        .ok_or_else(|| ServiceError::Protocol("ComfyUI 没有返回 checkpoint 列表".into()))?;
    list.iter()
        .find_map(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(str::to_string)
        .ok_or_else(|| {
            ServiceError::Protocol(
                "ComfyUI 没有可用 checkpoint；请把模型放进 models/checkpoints 后重启".into(),
            )
        })
}

pub(crate) fn comfy_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64
}

pub(crate) fn comfy_size(raw: Option<&str>) -> Result<(u64, u64), ServiceError> {
    let raw = raw.unwrap_or("1024x1024").trim().to_ascii_lowercase();
    if raw.is_empty() {
        return Ok((1024, 1024));
    }
    let normalized = raw.replace('×', "x");
    let (width, height) = match normalized.split_once('x') {
        Some((width, height)) => (width.trim(), height.trim()),
        None => (normalized.as_str(), normalized.as_str()),
    };
    let parse = |label: &str, value: &str| -> Result<u64, ServiceError> {
        value.parse::<u64>().map_err(|_| {
            ServiceError::Protocol(format!("ComfyUI 尺寸 {label} 不是整数: {value:?}"))
        })
    };
    let width = parse("width", width)?;
    let height = parse("height", height)?;
    if !(256..=2048).contains(&width) || !(256..=2048).contains(&height) {
        return Err(ServiceError::Protocol(
            "ComfyUI 尺寸必须在 256..2048 之间，例如 1024x1024".into(),
        ));
    }
    Ok((width / 8 * 8, height / 8 * 8))
}

pub(super) fn first_comfy_image(entry: &Value) -> Option<ComfyImageRef> {
    let outputs = entry.get("outputs")?.as_object()?;
    for node in outputs.values() {
        let Some(images) = node.get("images").and_then(Value::as_array) else {
            continue;
        };
        for image in images {
            let Some(filename) = image.get("filename").and_then(Value::as_str) else {
                continue;
            };
            if filename.trim().is_empty() {
                continue;
            }
            return Some(ComfyImageRef {
                filename: filename.to_string(),
                subfolder: image
                    .get("subfolder")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                kind: image
                    .get("type")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or("output")
                    .to_string(),
            });
        }
    }
    None
}

pub(crate) fn comfy_txt2img_workflow(
    prompt: &str,
    negative: &str,
    width: u64,
    height: u64,
    seed: u64,
    checkpoint: &str,
) -> Value {
    json!({
        "3": {
            "class_type": "KSampler",
            "inputs": {
                "seed": seed,
                "steps": 24,
                "cfg": 7.0,
                "sampler_name": "euler",
                "scheduler": "normal",
                "denoise": 1.0,
                "model": ["4", 0],
                "positive": ["6", 0],
                "negative": ["7", 0],
                "latent_image": ["5", 0]
            }
        },
        "4": {
            "class_type": "CheckpointLoaderSimple",
            "inputs": {"ckpt_name": checkpoint}
        },
        "5": {
            "class_type": "EmptyLatentImage",
            "inputs": {"width": width, "height": height, "batch_size": 1}
        },
        "6": {
            "class_type": "CLIPTextEncode",
            "inputs": {"text": prompt, "clip": ["4", 1]}
        },
        "7": {
            "class_type": "CLIPTextEncode",
            "inputs": {"text": negative, "clip": ["4", 1]}
        },
        "8": {
            "class_type": "VAEDecode",
            "inputs": {"samples": ["3", 0], "vae": ["4", 2]}
        },
        "9": {
            "class_type": "SaveImage",
            "inputs": {"filename_prefix": "dimworld", "images": ["8", 0]}
        }
    })
}

pub(crate) fn comfy_img2img_workflow(
    source: &str,
    prompt: &str,
    negative: &str,
    width: u64,
    height: u64,
    seed: u64,
    checkpoint: &str,
) -> Value {
    json!({
        "3": {
            "class_type": "KSampler",
            "inputs": {
                "seed": seed,
                "steps": 24,
                "cfg": 7.0,
                "sampler_name": "euler",
                "scheduler": "normal",
                "denoise": 0.55,
                "model": ["4", 0],
                "positive": ["6", 0],
                "negative": ["7", 0],
                "latent_image": ["11", 0]
            }
        },
        "4": {
            "class_type": "CheckpointLoaderSimple",
            "inputs": {"ckpt_name": checkpoint}
        },
        "6": {
            "class_type": "CLIPTextEncode",
            "inputs": {"text": prompt, "clip": ["4", 1]}
        },
        "7": {
            "class_type": "CLIPTextEncode",
            "inputs": {"text": negative, "clip": ["4", 1]}
        },
        "8": {
            "class_type": "VAEDecode",
            "inputs": {"samples": ["3", 0], "vae": ["4", 2]}
        },
        "9": {
            "class_type": "SaveImage",
            "inputs": {"filename_prefix": "dimworld-edit", "images": ["8", 0]}
        },
        "10": {
            "class_type": "LoadImage",
            "inputs": {"image": source}
        },
        "11": {
            "class_type": "VAEEncode",
            "inputs": {"pixels": ["12", 0], "vae": ["4", 2]}
        },
        "12": {
            "class_type": "ImageScale",
            "inputs": {
                "image": ["10", 0],
                "upscale_method": "lanczos",
                "width": width,
                "height": height,
                "crop": "center"
            }
        }
    })
}

pub(crate) fn apply_comfy_template(value: Value, vars: &[(&str, Value)]) -> Value {
    match value {
        Value::String(text) => {
            if let Some(name) = text
                .strip_prefix("{{")
                .and_then(|value| value.strip_suffix("}}"))
                && let Some((_, value)) = vars.iter().find(|(key, _)| *key == name)
            {
                return value.clone();
            }
            let mut text = text;
            for (name, value) in vars {
                let replacement = match value {
                    Value::String(value) => value.clone(),
                    other => other.to_string(),
                };
                text = text.replace(&format!("{{{{{name}}}}}"), &replacement);
            }
            Value::String(text)
        }
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(|item| apply_comfy_template(item, vars))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, apply_comfy_template(value, vars)))
                .collect(),
        ),
        other => other,
    }
}

pub(crate) fn contains_comfy_placeholder(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains("{{") && text.contains("}}"),
        Value::Array(items) => items.iter().any(contains_comfy_placeholder),
        Value::Object(map) => map.values().any(contains_comfy_placeholder),
        _ => false,
    }
}
