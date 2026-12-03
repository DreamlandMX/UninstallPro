//! 界面语言。窗口版由前端用 `set_language` 告诉后端；命令行版按 `--lang` 或系统界面语言。
//! 用法：`tr("中文", "English")` 取固定文字；`tf!("中文 {x}", "English {x}")` 带参数。
//! 默认中文（测试里断言的都是中文）。

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

static EN: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// 只对当前线程生效的覆盖（测试用，免得影响并行跑的其他测试）
    static OVERRIDE: Cell<Option<bool>> = const { Cell::new(None) };
}

pub fn set_en(en: bool) {
    EN.store(en, Ordering::Relaxed);
}

pub fn is_en() -> bool {
    OVERRIDE.with(|o| o.get()).unwrap_or_else(|| EN.load(Ordering::Relaxed))
}

/// 按当前语言挑一个
pub fn tr(zh: &'static str, en: &'static str) -> &'static str {
    if is_en() { en } else { zh }
}

/// 解析语言名：zh / zh-CN / en / en-US …；认不出返回 None
pub fn parse(s: &str) -> Option<bool> {
    let s = s.trim().to_ascii_lowercase();
    if s.starts_with("zh") || s == "cn" {
        Some(false)
    } else if s.starts_with("en") {
        Some(true)
    } else {
        None
    }
}

/// 系统界面语言是不是中文以外的语言（是就用英文）
#[cfg(windows)]
pub fn system_is_en() -> bool {
    use windows::Win32::Globalization::GetUserDefaultUILanguage;
    // 主语言号在低 10 位，中文是 0x04
    let lang = unsafe { GetUserDefaultUILanguage() };
    lang & 0x3ff != 0x04
}

#[cfg(not(windows))]
pub fn system_is_en() -> bool {
    true
}

/// 带参数的文字：两种语言各写一个 format 模板
#[macro_export]
macro_rules! tf {
    ($zh:literal, $en:literal $(,)?) => {
        if $crate::i18n::is_en() { format!($en) } else { format!($zh) }
    };
    ($zh:literal, $en:literal, $($arg:tt)*) => {
        if $crate::i18n::is_en() { format!($en, $($arg)*) } else { format!($zh, $($arg)*) }
    };
}

#[cfg(test)]
pub fn with_lang<R>(en: bool, f: impl FnOnce() -> R) -> R {
    let old = OVERRIDE.with(|o| o.replace(Some(en)));
    let r = f();
    OVERRIDE.with(|o| o.set(old));
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_by_language() {
        assert_eq!(with_lang(false, || tr("删除", "Delete")), "删除");
        assert_eq!(with_lang(true, || tr("删除", "Delete")), "Delete");
        let n = 3;
        assert_eq!(with_lang(true, || tf!("{n} 个文件", "{n} files")), "3 files");
        assert_eq!(with_lang(false, || tf!("{} 个文件", "{} files", n)), "3 个文件");
    }

    #[test]
    fn parses_names() {
        assert_eq!(parse("zh-CN"), Some(false));
        assert_eq!(parse("EN"), Some(true));
        assert_eq!(parse("en-US"), Some(true));
        assert_eq!(parse("fr"), None);
    }
}
