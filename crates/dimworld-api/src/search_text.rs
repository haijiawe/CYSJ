//! 大小写不敏感检索的小工具。
//!
//! 不能拿 `to_lowercase()` 结果里的字节下标直接切原串：`İ`（U+0130）转小写后
//! 会展开成 `i` + 组合点，`ẞ` 等字符也会改变字节长度，下标落到原串中间就会
//! panic 或摘错位置。这里把折叠后的每个字符映射回原串字符下标，再交给调用方
//! 按字符截取。

/// 在 `text` 中大小写不敏感地查找 `needle`，返回命中起点的原串字符下标
/// （不是字节下标）。空 `needle` 返回 `Some(0)`。
pub(crate) fn lowercase_char_index(text: &str, needle: &str) -> Option<usize> {
    let needle = needle.to_lowercase();
    if needle.is_empty() {
        return Some(0);
    }
    let mut folded = String::new();
    let mut origin = Vec::new();
    for (char_index, ch) in text.chars().enumerate() {
        for lower in ch.to_lowercase() {
            folded.push(lower);
            origin.push(char_index);
        }
    }
    let byte_index = folded.find(&needle)?;
    let folded_char_index = folded[..byte_index].chars().count();
    origin.get(folded_char_index).copied()
}

#[cfg(test)]
mod tests {
    use super::lowercase_char_index;

    #[test]
    fn finds_ascii_case_insensitively() {
        assert_eq!(lowercase_char_index("Hello World", "world"), Some(6));
    }

    #[test]
    fn maps_expanding_lowercase_back_to_original_chars() {
        let text = "İ中文内容";
        assert_eq!(lowercase_char_index(text, "中文"), Some(1));
        let mut chars = text.chars();
        assert_eq!(chars.nth(1), Some('中'));
    }

    #[test]
    fn handles_extra_expansions_and_missing_needle() {
        assert_eq!(lowercase_char_index("İİ中文", "中文"), Some(2));
        assert_eq!(lowercase_char_index("ẞx", "ßx"), Some(0));
        assert_eq!(lowercase_char_index("abc", "zzz"), None);
        assert_eq!(lowercase_char_index("abc", ""), Some(0));
    }
}
