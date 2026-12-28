/// Minimal bilingual message catalog.
///
/// Language resolution order:
///   1. PYPICKER_LANG environment variable ("zh-CN" / "en-US")
///   2. LANG / LC_ALL on Unix
///   3. Default: zh-CN on Windows with Chinese UI (TODO: call
///      GetUserDefaultUILanguage via windows-rs), en-US otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    ZhCn,
    EnUs,
}

pub fn detect_lang() -> Lang {
    if let Ok(v) = std::env::var("PYPICKER_LANG") {
        return parse_lang(&v).unwrap_or(Lang::EnUs);
    }
    for key in ["LC_ALL", "LANG"] {
        if let Ok(v) = std::env::var(key) {
            if let Some(l) = parse_lang(&v) {
                return l;
            }
        }
    }
    // TODO: query GetUserDefaultUILanguage on Windows for a real default.
    Lang::EnUs
}

pub fn parse_lang(s: &str) -> Option<Lang> {
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("zh") {
        Some(Lang::ZhCn)
    } else if lower.starts_with("en") {
        Some(Lang::EnUs)
    } else {
        None
    }
}

pub fn error(lang: Lang, msg: &str) -> String {
    match lang {
        Lang::ZhCn => format!("错误: {msg}"),
        Lang::EnUs => format!("error: {msg}"),
    }
}

pub fn t(lang: Lang, key: &str) -> &'static str {
    match (lang, key) {
        (Lang::ZhCn, "no_versions") => "尚未安装任何 Python 版本。使用 `pyp rel` 查看可安装版本。",
        (Lang::EnUs, "no_versions") => "No Python versions installed. Run `pyp rel` to list available ones.",
        (Lang::ZhCn, "not_implemented") => "该命令尚未实现（骨架阶段）。",
        (Lang::EnUs, "not_implemented") => "This command is not implemented yet (skeleton stage).",
        (Lang::ZhCn, "current_none") => "当前未设置系统默认版本（current 槽位为空）。",
        (Lang::EnUs, "current_none") => "No system default is set (the `current` slot is empty).",
        (Lang::ZhCn, "config_path") => "配置文件",
        (Lang::EnUs, "config_path") => "Config file",
        (Lang::ZhCn, "config_exists") => "存在",
        (Lang::EnUs, "config_exists") => "exists",
        (Lang::ZhCn, "config_missing") => "不存在（使用默认值）",
        (Lang::EnUs, "config_missing") => "missing (using defaults)",
        (Lang::ZhCn, "root") => "版本根目录",
        (Lang::EnUs, "root") => "Root dir",
        (Lang::ZhCn, "cache") => "缓存目录",
        (Lang::EnUs, "cache") => "Cache dir",
        (Lang::ZhCn, "lang") => "语言",
        (Lang::EnUs, "lang") => "Language",
        (Lang::ZhCn, "installed_versions") => "已安装版本",
        (Lang::EnUs, "installed_versions") => "Installed versions",
        _ => "",
    }
}
