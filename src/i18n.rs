//! Interface translations (the 12 languages OneCalendar offers) and
//! localized day and month names.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

#[path = "i18n_table.rs"]
mod table;

pub const LANGS: [(&str, &str); 12] = [
    ("en", "English"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("it", "Italiano"),
    ("es", "Español"),
    ("ca", "Català"),
    ("nl", "Nederlands"),
    ("pt", "Português"),
    ("zh", "中文"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("hi", "हिन्दी"),
];

const LOCALES: [chrono::Locale; 12] = [
    chrono::Locale::en_US,
    chrono::Locale::de_DE,
    chrono::Locale::fr_FR,
    chrono::Locale::it_IT,
    chrono::Locale::es_ES,
    chrono::Locale::ca_ES,
    chrono::Locale::nl_NL,
    chrono::Locale::pt_PT,
    chrono::Locale::zh_CN,
    chrono::Locale::ja_JP,
    chrono::Locale::ko_KR,
    chrono::Locale::hi_IN,
];

static CURRENT: AtomicUsize = AtomicUsize::new(0);

fn index() -> &'static HashMap<&'static str, &'static [&'static str; 12]> {
    static M: OnceLock<HashMap<&'static str, &'static [&'static str; 12]>> = OnceLock::new();
    M.get_or_init(|| table::TABLE.iter().map(|row| (row[0], row)).collect())
}

/// Language code from the desktop's locale (LANG), if Calvista supports it.
pub fn system_language() -> &'static str {
    let lang = std::env::var("LC_MESSAGES")
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default()
        .to_lowercase();
    LANGS.iter().find(|(c, _)| lang.starts_with(c)).map(|(c, _)| *c).unwrap_or("en")
}

/// "" = follow the system.
pub fn set_language(code: &str) {
    let code = if code.is_empty() { system_language() } else { code };
    let i = LANGS.iter().position(|(c, _)| *c == code).unwrap_or(0);
    CURRENT.store(i, Ordering::Relaxed);
}

/// Translates an interface string (falls back to English).
pub fn t(s: &'static str) -> &'static str {
    let i = CURRENT.load(Ordering::Relaxed);
    if i == 0 {
        return s;
    }
    index().get(s).map(|row| row[i]).unwrap_or(s)
}

/// Rewrites an English date pattern (month before day) into the usual
/// order for the interface language.
fn localize_pattern(fmt: &str, lang: usize) -> String {
    if lang == 0 {
        return fmt.to_string();
    }
    let weekday = if fmt.contains("%A") { Some("%A") } else if fmt.contains("%a") { Some("%a") } else { None };
    let month = if fmt.contains("%B") { Some("%B") } else if fmt.contains("%b") { Some("%b") } else { None };
    let day = fmt.contains("%-d") || fmt.contains("%d");
    let year = fmt.contains("%Y");
    let code = LANGS[lang].0;
    let cjk = matches!(code, "zh" | "ja" | "ko");
    if cjk {
        let (y, m, d) = if code == "ko" { ("년 ", "월", "일") } else { ("年", "月", "日") };
        let mut out = String::new();
        if year {
            out.push_str(&format!("%Y{y}"));
        }
        if month.is_some() {
            out.push_str(&format!("%-m{m}"));
            if code == "ko" && day {
                out.push(' ');
            }
        }
        if day {
            out.push_str(&format!("%-d{d}"));
        }
        if let Some(w) = weekday {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(w);
        }
        return if out.is_empty() { fmt.to_string() } else { out };
    }
    // Only reorder full dates; leave fragments such as "%-d, %Y" alone.
    let (Some(m), true) = (month, day) else {
        return fmt.replace(", %Y", " %Y");
    };
    let mut out = String::new();
    if let Some(w) = weekday {
        out.push_str(w);
        out.push_str(if code == "de" { ", " } else { " " });
    }
    out.push_str(if code == "de" { "%-d. " } else { "%-d " });
    out.push_str(m);
    if year {
        out.push_str(" %Y");
    }
    out
}

/// Formats dates with day and month names in the interface language.
pub trait LFormat {
    fn lformat(&self, fmt: &str) -> String;
}

impl LFormat for chrono::NaiveDate {
    fn lformat(&self, fmt: &str) -> String {
        let i = CURRENT.load(Ordering::Relaxed);
        self.format_localized(&localize_pattern(fmt, i), LOCALES[i]).to_string()
    }
}

impl<Tz: chrono::TimeZone> LFormat for chrono::DateTime<Tz>
where
    Tz::Offset: std::fmt::Display,
{
    fn lformat(&self, fmt: &str) -> String {
        let i = CURRENT.load(Ordering::Relaxed);
        self.format_localized(&localize_pattern(fmt, i), LOCALES[i]).to_string()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn patterns() {
        assert_eq!(super::localize_pattern("%A, %B %-d, %Y", 1), "%A, %-d. %B %Y");
        assert_eq!(super::localize_pattern("%a, %b %-d", 2), "%a %-d %b");
        assert_eq!(super::localize_pattern("%B %Y", 9), "%Y年%-m月");
        assert_eq!(super::localize_pattern("%A, %B %-d, %Y", 10), "%Y년 %-m월 %-d일 %A");
    }

    #[test]
    fn table_has_no_duplicates() {
        let mut seen = std::collections::HashSet::new();
        for row in super::table::TABLE {
            assert!(seen.insert(row[0]), "duplicate entry: {}", row[0]);
            for cell in row.iter() {
                assert!(!cell.is_empty(), "empty translation for {}", row[0]);
            }
        }
    }
}
