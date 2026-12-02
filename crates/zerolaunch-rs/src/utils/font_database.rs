//! 系统字体枚举工具：通过 Windows DirectWrite 查询系统字体集合。

use std::collections::HashSet;

use tracing::warn;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteLocalizedStrings,
    DWRITE_FACTORY_TYPE_SHARED,
};

/// 枚举当前系统已安装的字体家族名称。
///
/// 通过 Windows DirectWrite 系统字体集合查询，优先返回中文本地化名称（简体中文优先，
/// 其次其他中文区域），缺失时回退到英文或首个可用名称。
///
/// 参数：无。
/// 返回：去重后的字体家族名称集合；DirectWrite 初始化或读取失败时记录告警并返回空集合。
pub fn get_fonts() -> HashSet<String> {
    let mut result = HashSet::new();
    let factory: IDWriteFactory = match unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) } {
        Ok(factory) => factory,
        Err(error) => {
            warn!("创建 DirectWrite 工厂失败，无法枚举系统字体: {error}");
            return result;
        }
    };

    let mut collection: Option<IDWriteFontCollection> = None;
    if let Err(error) = unsafe { factory.GetSystemFontCollection(&mut collection, true) } {
        warn!("获取 DirectWrite 系统字体集合失败: {error}");
        return result;
    }
    let Some(collection) = collection else {
        return result;
    };

    let family_count = unsafe { collection.GetFontFamilyCount() };
    for index in 0..family_count {
        let Ok(family) = (unsafe { collection.GetFontFamily(index) }) else {
            continue;
        };
        let Ok(names) = (unsafe { family.GetFamilyNames() }) else {
            continue;
        };
        if let Some(name) = pick_family_name(&names) {
            result.insert(name);
        }
    }

    result
}

/// 从字体家族的本地化名称表中挑选最合适的显示名。
///
/// 参数：`names` - DirectWrite 返回的字体家族本地化名称集合。
/// 返回：优先简体中文（`zh-cn`/`zh-hans`），其次任意 `zh-*` 中文区域，再次 `en-us`，
///       最后回退索引 0；名称表为空或读取失败时返回 `None`。
fn pick_family_name(names: &IDWriteLocalizedStrings) -> Option<String> {
    for locale in [w!("zh-cn"), w!("zh-hans")] {
        if let Some(index) = find_locale_index(names, locale) {
            if let Some(name) = read_localized_string(names, index) {
                return Some(name);
            }
        }
    }

    let count = unsafe { names.GetCount() };
    for index in 0..count {
        if read_locale_name(names, index).is_some_and(|locale| is_chinese_locale(&locale)) {
            if let Some(name) = read_localized_string(names, index) {
                return Some(name);
            }
        }
    }

    if let Some(index) = find_locale_index(names, w!("en-us")) {
        if let Some(name) = read_localized_string(names, index) {
            return Some(name);
        }
    }

    if count > 0 {
        return read_localized_string(names, 0);
    }
    None
}

/// 查找指定区域标签在本地化名称表中的索引。
///
/// 参数：`names` - 本地化名称集合；`locale` - BCP-47 区域标签（如 `zh-cn`）。
/// 返回：命中时返回对应索引，不存在或查询失败返回 `None`。
fn find_locale_index(names: &IDWriteLocalizedStrings, locale: PCWSTR) -> Option<u32> {
    let mut index = 0u32;
    let mut exists = BOOL(0);
    unsafe { names.FindLocaleName(locale, &mut index, &mut exists) }.ok()?;
    exists.as_bool().then_some(index)
}

/// 读取本地化名称表中指定索引对应的区域标签。
///
/// 参数：`names` - 本地化名称集合；`index` - 条目索引。
/// 返回：区域标签字符串；读取失败时返回 `None`。
fn read_locale_name(names: &IDWriteLocalizedStrings, index: u32) -> Option<String> {
    let length = unsafe { names.GetLocaleNameLength(index) }.ok()? as usize;
    let mut buffer = vec![0u16; length + 1];
    unsafe { names.GetLocaleName(index, &mut buffer) }.ok()?;
    Some(String::from_utf16_lossy(&buffer[..length]))
}

/// 读取本地化名称表中指定索引对应的字体显示名。
///
/// 参数：`names` - 本地化名称集合；`index` - 条目索引。
/// 返回：非空字体名称；空串或读取失败时返回 `None`。
fn read_localized_string(names: &IDWriteLocalizedStrings, index: u32) -> Option<String> {
    let length = unsafe { names.GetStringLength(index) }.ok()? as usize;
    if length == 0 {
        return None;
    }
    let mut buffer = vec![0u16; length + 1];
    unsafe { names.GetString(index, &mut buffer) }.ok()?;
    let text = String::from_utf16_lossy(&buffer[..length]);
    (!text.is_empty()).then_some(text)
}

/// 判断 BCP-47 区域标签是否属于中文区域（如 `zh`、`zh-CN`、`zh-Hant-TW`）。
///
/// 参数：`locale` - 区域标签字符串。
/// 返回：主语言子标签为 `zh`（忽略大小写）时返回 `true`。
fn is_chinese_locale(locale: &str) -> bool {
    locale
        .split(['-', '_'])
        .next()
        .is_some_and(|primary| primary.eq_ignore_ascii_case("zh"))
}

#[cfg(test)]
mod tests {
    use super::is_chinese_locale;

    #[test]
    fn chinese_locale_matching_handles_bcp47_variants() {
        assert!(is_chinese_locale("zh"));
        assert!(is_chinese_locale("zh-CN"));
        assert!(is_chinese_locale("zh-Hans"));
        assert!(is_chinese_locale("ZH-Hant-TW"));
        assert!(!is_chinese_locale("en-US"));
        assert!(!is_chinese_locale("ja-JP"));
        assert!(!is_chinese_locale("zhx-CN"));
    }
}
