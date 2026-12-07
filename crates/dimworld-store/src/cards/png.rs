//! PNG 角色卡读写：只操作 `tEXt` 块，不解码像素。
//!
//! 为什么不引 `png` crate：我们只需要“扫描块 + 插块”，手写 40 行比拉一个
//! 编解码依赖更可控；IDAT 原样保留，不会重编码损坏画质。

use std::io::Write;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::{Compression, write::ZlibEncoder};
use serde_json::Value;

use crate::StoreError;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn make_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 12);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let crc = crc32(&out[4..]);
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

/// 从角色卡 PNG 里读 `ccv3`（优先）或 `chara` 块（base64 JSON）。
///  V3 卡可能只写 `ccv3`，不能只认旧块。
pub fn read_card_json(png: &[u8]) -> Result<Value, StoreError> {
    if !png.starts_with(&SIGNATURE) {
        return Err(StoreError::Card("不是合法的 PNG 文件".into()));
    }
    let mut chara: Option<Value> = None;
    let mut ccv3: Option<Value> = None;
    let mut pos = 8usize;
    while pos + 8 <= png.len() {
        let len = u32::from_be_bytes([png[pos], png[pos + 1], png[pos + 2], png[pos + 3]]) as usize;
        let kind = &png[pos + 4..pos + 8];
        let data_start = pos + 8;
        let data_end = data_start.saturating_add(len);
        if data_end + 4 > png.len() {
            break;
        }
        if kind == b"tEXt" {
            let data = &png[data_start..data_end];
            if let Some(nul) = data.iter().position(|b| *b == 0) {
                let keyword = &data[..nul];
                let target = if keyword == b"chara".as_slice() {
                    Some(&mut chara)
                } else if keyword == b"ccv3".as_slice() {
                    Some(&mut ccv3)
                } else {
                    None
                };
                if let Some(target) = target {
                    let text = String::from_utf8_lossy(&data[nul + 1..]);
                    if let Ok(decoded) = STANDARD.decode(text.trim())
                        && let Ok(value) = serde_json::from_slice(&decoded)
                    {
                        *target = Some(value);
                    }
                }
            }
        }
        pos = data_end + 4;
    }
    ccv3.or(chara)
        .ok_or_else(|| StoreError::Card("PNG 中没有 chara 或 ccv3 角色卡块".into()))
}

fn base_png(size: u32) -> Result<Vec<u8>, StoreError> {
    let size = size.max(1);
    let mut out = Vec::new();
    out.extend_from_slice(&SIGNATURE);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&size.to_be_bytes());
    ihdr.extend_from_slice(&size.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(2); // color type: RGB
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    out.extend_from_slice(&make_chunk(b"IHDR", &ihdr));

    // 一行像素：filter byte + RGB。深蓝灰，避免 1x1 纯黑太扎眼。
    let raw = [0u8, 0x33, 0x66, 0x99];
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&raw)?;
    let idat = encoder.finish()?;
    out.extend_from_slice(&make_chunk(b"IDAT", &idat));
    out.extend_from_slice(&make_chunk(b"IEND", &[]));
    Ok(out)
}

/// 生成一张 1x1 头像 PNG，并把角色卡 JSON 写进 `chara` 与 `ccv3` 块。
pub fn write_card_png(card_json: &str, size: u32) -> Result<Vec<u8>, StoreError> {
    let base = base_png(size)?;
    insert_card_chunks(&base, card_json)
}

/// 在已有角色卡 PNG 上就地替换 `chara`/`ccv3` 块。IDAT 原样保留，
/// 像素头像不会丢；同时写两份让新旧客户端都能读。
pub fn update_card_json(png: &[u8], card_json: &str) -> Result<Vec<u8>, StoreError> {
    if !png.starts_with(&SIGNATURE) {
        return Err(StoreError::Card("不是合法的 PNG 文件".into()));
    }
    insert_card_chunks(png, card_json)
}

fn insert_card_chunks(base: &[u8], card_json: &str) -> Result<Vec<u8>, StoreError> {
    let chara = make_chunk(
        b"tEXt",
        format!("chara\0{}", STANDARD.encode(card_json.as_bytes())).as_bytes(),
    );
    let ccv3 = make_chunk(
        b"tEXt",
        format!("ccv3\0{}", STANDARD.encode(card_json.as_bytes())).as_bytes(),
    );
    let mut out = Vec::with_capacity(base.len() + chara.len() + ccv3.len() + 8);
    out.extend_from_slice(&SIGNATURE);

    let mut pos = 8usize;
    let mut inserted = false;
    while pos + 8 <= base.len() {
        let len =
            u32::from_be_bytes([base[pos], base[pos + 1], base[pos + 2], base[pos + 3]]) as usize;
        let kind = &base[pos + 4..pos + 8];
        let end = pos + 8 + len + 4;
        if end > base.len() {
            return Err(StoreError::Card("PNG 块长度越界".into()));
        }
        let is_old_card = kind == b"tEXt" && {
            let data = &base[pos + 8..pos + 8 + len];
            data.iter()
                .position(|b| *b == 0)
                .map(|nul| {
                    &data[..nul] == b"chara".as_slice() || &data[..nul] == b"ccv3".as_slice()
                })
                .unwrap_or(false)
        };
        if !is_old_card {
            out.extend_from_slice(&base[pos..end]);
        }
        if kind == b"IHDR" && !inserted {
            out.extend_from_slice(&chara);
            out.extend_from_slice(&ccv3);
            inserted = true;
        }
        pos = end;
    }
    if !inserted {
        return Err(StoreError::Card("PNG 缺少 IHDR".into()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_png_roundtrip() {
        let json = serde_json::json!({
            "spec": "chara_card_v2",
            "spec_version": "2.0",
            "data": { "name": "白露", "description": "测试角色" }
        });
        let png = write_card_png(&json.to_string(), 1).unwrap();
        assert!(png.starts_with(&SIGNATURE));
        let back = read_card_json(&png).unwrap();
        assert_eq!(back["data"]["name"], "白露");
    }

    #[test]
    fn reads_v3_only_ccv3_card() {
        let json = serde_json::json!({
            "spec": "chara_card_v3",
            "spec_version": "3.0",
            "data": { "name": "Lyra", "description": "V3 only" }
        });
        let base = base_png(1).unwrap();
        let chunk = make_chunk(
            b"tEXt",
            format!("ccv3\0{}", STANDARD.encode(json.to_string().as_bytes())).as_bytes(),
        );
        let mut png = base;
        png.extend_from_slice(&chunk);
        let back = read_card_json(&png).unwrap();
        assert_eq!(back["data"]["description"], "V3 only");
    }

    #[test]
    fn rejects_non_png() {
        assert!(read_card_json(b"not a png").is_err());
    }
}
