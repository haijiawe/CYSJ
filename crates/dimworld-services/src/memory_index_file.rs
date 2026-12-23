//! 向量索引文件解析、去重与尾部完整性检查。

use super::*;

pub(super) fn parse_index(text: &str) -> Result<VectorIndex, ServiceError> {
    let mut lines = text.lines();
    let Some(first) = lines.next() else {
        return Ok(VectorIndex::default());
    };
    if !first.contains(FORMAT_TAG) {
        let index = serde_json::from_str::<VectorIndex>(text)?;
        return Ok(dedup(index));
    }
    let header: IndexHeader = serde_json::from_str(first)?;
    let mut entries = Vec::new();
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(entry) = serde_json::from_str::<VectorEntry>(line) {
            entries.push(entry);
        }
    }
    Ok(dedup(VectorIndex {
        model: header.model,
        entries,
    }))
}

/// 按 id 去重，后者胜出。
///
/// 两个生成请求同时做完、各自触发一次自动索引时，两次 append 都会成功，
/// 同一条消息就会在文件里出现两遍——召回时返回两条一模一样的，白吃两份预算。
/// 与其在写路径上加锁（锁不到跨进程），不如在唯一的读出口兜一次。
/// 正常情况下没有重复，先用借用版 HashSet 扫一遍，命中才做真正的去重。
pub(super) fn dedup(mut index: VectorIndex) -> VectorIndex {
    if index.entries.len() < 2 {
        return index;
    }
    let mut seen = std::collections::HashSet::with_capacity(index.entries.len());
    if index
        .entries
        .iter()
        .all(|entry| seen.insert(entry.id.as_str()))
    {
        return index;
    }
    // 重复时原位覆盖：顺序按第一次出现，内容用最后一次。
    let mut slot: std::collections::HashMap<String, usize> =
        std::collections::HashMap::with_capacity(index.entries.len());
    let mut kept: Vec<VectorEntry> = Vec::with_capacity(index.entries.len());
    for entry in index.entries.drain(..) {
        if let Some(&at) = slot.get(&entry.id) {
            kept[at] = entry;
        } else {
            slot.insert(entry.id.clone(), kept.len());
            kept.push(entry);
        }
    }
    index.entries = kept;
    index
}

/// 一次 open 同时判断两件事：首行是不是新格式（能不能追加）、末尾是不是换行（有没有写断）。
///
/// 拆成两次 open 的话每次都要重新打开同一个文件，在 Windows 上要多付一次
/// 杀毒/索引器的首次访问成本，实测每轮多 100 μs 以上。
pub(super) fn inspect_tail(path: &Path) -> (bool, bool) {
    let Ok(mut file) = fs::OpenOptions::new().read(true).open(path) else {
        return (false, true);
    };
    let Ok(len) = file.metadata().map(|meta| meta.len()) else {
        return (false, true);
    };
    // 首行读 256 字节就够覆盖 header 和格式标记。
    let mut head = Vec::with_capacity(256);
    if (&file).take(256).read_to_end(&mut head).is_err() {
        return (false, true);
    }
    let head = String::from_utf8_lossy(&head);
    let format_ok = head.split('\n').next().unwrap_or("").contains(FORMAT_TAG);
    if len == 0 {
        return (format_ok, true);
    }
    let tail_ok = file
        .seek(SeekFrom::End(-1))
        .and_then(|_| {
            let mut last = [0u8; 1];
            file.read_exact(&mut last)?;
            Ok(last[0] == b'\n')
        })
        .unwrap_or(true);
    (format_ok, tail_ok)
}
