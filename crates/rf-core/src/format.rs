use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Mutex;

use chrono::{DateTime, Local, TimeZone};

static ENGLISH: AtomicBool = AtomicBool::new(false);
static DECIMAL: AtomicBool = AtomicBool::new(false);
static DATE_STYLE: AtomicU8 = AtomicU8::new(0);

/// How dates are shown (Settings → General → Date format).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateStyle {
    /// Recent times as "5 dakika önce", older ones as a short date.
    Relative,
    /// "05.11.2026 13:45"
    Local,
    /// ISO 8601 "2026-11-05 13:45"
    Universal,
    /// The user's Windows short date and time ("11/17/2026 9:30 AM"), read from the locale.
    System,
}

pub fn set_date_style(s: DateStyle) {
    DATE_STYLE.store(s as u8, Ordering::Relaxed);
}

fn date_style() -> DateStyle {
    match DATE_STYLE.load(Ordering::Relaxed) {
        0 => DateStyle::Relative,
        1 => DateStyle::Local,
        2 => DateStyle::Universal,
        _ => DateStyle::System,
    }
}

/// The Windows short date and time as a chrono format ("%-m/%-d/%Y %-I:%M %p"): the list one
/// without seconds, the details one with. Before the app sets it (and off Windows) the plain
/// local form "05.11.2026 13:45" is used.
static SYSTEM: Mutex<Option<(String, String)>> = Mutex::new(None);

/// The two chrono formats built from the user's Windows locale: for the lists ("M/d/yyyy
/// h:mm tt") and for the details ("M/d/yyyy h:mm:ss tt").
pub fn set_system_format(list: String, full: String) {
    *SYSTEM.lock().unwrap() = (!list.is_empty()).then_some((list, full));
}

/// Sizes in powers of 1000 instead of 1024 (Settings → Files & folders → Size format).
pub fn set_decimal_sizes(on: bool) {
    DECIMAL.store(on, Ordering::Relaxed);
}

/// UI language switch for the few words in number formats: English uses "bytes" and a decimal
/// point; the default (Turkish) uses "bayt" and a decimal comma.
pub fn set_english(on: bool) {
    ENGLISH.store(on, Ordering::Relaxed);
}

/// The words of the relative times ("5 minutes ago"), in the UI language.
///
/// This crate has no translation table of its own (the texts live in `rf-app`), so the app hands the words over instead of a
/// flag: `set_english` alone made every language but Turkish say "3 h ago". The function is asked for a template ("{n} min ago",
/// "vor {n} Min.", "3 分钟前") and puts the number in where `{n}` stands.
pub type RelativeWords = fn(Relative) -> &'static str;

static RELATIVE_WORDS: std::sync::OnceLock<RelativeWords> = std::sync::OnceLock::new();

/// Gives the relative times their words. Set once (a second call changes nothing).
pub fn set_relative_words(f: RelativeWords) {
    let _ = RELATIVE_WORDS.set(f);
}

/// A span of the relative times: what a "… ago" text counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relative {
    /// "just now"
    Now,
    /// "5 minutes ago"
    Minute,
    /// "3 hours ago"
    Hour,
    /// "2 days ago"
    Day,
}

/// The words for a language nothing was handed over for: English, or Turkish when `set_english` was not called.
fn english_relative(kind: Relative) -> &'static str {
    match kind {
        Relative::Now => "just now",
        Relative::Minute => "{n} min ago",
        Relative::Hour => "{n} h ago",
        Relative::Day => "{n} d ago",
    }
}

/// Turkish, for the tests and the places that run before the app hands its words over.
fn turkish_relative(kind: Relative) -> &'static str {
    match kind {
        Relative::Now => "az önce",
        Relative::Minute => "{n} dakika önce",
        Relative::Hour => "{n} saat önce",
        Relative::Day => "{n} gün önce",
    }
}

/// A relative time with its number: "5 min ago", "az önce". The words come from [`set_relative_words`]; without it, English or
/// Turkish by `en` (the flag `set_english` sets).
fn relative(kind: Relative, n: i64, en: bool) -> String {
    let template = match RELATIVE_WORDS.get() {
        Some(f) => f(kind),
        None if en => english_relative(kind),
        None => turkish_relative(kind),
    };
    template.replace("{n}", &n.to_string())
}

/// "0 bayt", "512 bayt", "1,2 KB", "34,5 MB", "1,02 GB" (Turkish decimal comma).
pub fn size(bytes: u64) -> String {
    size_with(bytes, ENGLISH.load(Ordering::Relaxed), DECIMAL.load(Ordering::Relaxed))
}

fn size_with(bytes: u64, en: bool, decimal: bool) -> String {
    let base: f64 = if decimal { 1000.0 } else { 1024.0 };
    let units: [&str; 6] = [if en { "bytes" } else { "bayt" }, "KB", "MB", "GB", "TB", "PB"];
    if (bytes as f64) < base {
        return format!("{bytes} {}", units[0]);
    }
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= base && u < units.len() - 1 {
        v /= base;
        u += 1;
    }
    let s = if v >= 100.0 {
        format!("{v:.0}")
    } else if v >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    let s = if en { s } else { s.replace('.', ",") };
    format!("{s} {}", units[u])
}

/// A file time in the chosen [`DateStyle`].
pub fn datetime(ms: i64) -> String {
    let now = chrono::Local::now().timestamp_millis();
    datetime_with(ms, date_style(), now, ENGLISH.load(Ordering::Relaxed))
}

/// Always the full local date-time "05.11.2026 03:51:07" (details, tooltips), in the user's
/// Windows format when it is known.
pub fn datetime_full(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    let chrono::LocalResult::Single(dt) = Local.timestamp_millis_opt(ms) else { return String::new() };
    system_format(&dt, true)
}

fn datetime_with(ms: i64, style: DateStyle, now: i64, en: bool) -> String {
    if ms <= 0 {
        return String::new();
    }
    let chrono::LocalResult::Single(dt) = Local.timestamp_millis_opt(ms) else { return String::new() };
    match style {
        DateStyle::Universal => dt.format("%Y-%m-%d %H:%M").to_string(),
        DateStyle::Local => dt.format("%d.%m.%Y %H:%M").to_string(),
        DateStyle::System => system_format(&dt, false),
        DateStyle::Relative => {
            let secs = (now - ms) / 1000;
            let (kind, n) = match secs {
                s if s < 0 => return system_format(&dt, false),
                s if s < 45 => return relative(Relative::Now, 0, en),
                s if s < 3600 => (Relative::Minute, ((s + 30) / 60).max(1)),
                s if s < 86_400 => (Relative::Hour, s / 3600),
                s if s < 7 * 86_400 => (Relative::Day, s / 86_400),
                // a week back and more: the user's short date and time
                _ => return system_format(&dt, false),
            };
            relative(kind, n, en)
        }
    }
}

/// A date in the user's Windows format (falls back to the plain local one before the app has
/// read the locale, as in tests and off Windows).
fn system_format(dt: &DateTime<Local>, with_seconds: bool) -> String {
    let guard = SYSTEM.lock().unwrap();
    match guard.as_ref() {
        Some((list, full)) => dt.format(if with_seconds { full } else { list }).to_string(),
        None => dt.format("%d.%m.%Y %H:%M").to_string(),
    }
}

/// Windows FILETIME (100ns since 1601) → Unix ms.
pub fn filetime_to_unix_ms(ft: u64) -> i64 {
    if ft == 0 {
        return 0;
    }
    (ft / 10_000) as i64 - 11_644_473_600_000
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size(0), "0 bayt");
        assert_eq!(size(1023), "1023 bayt");
        assert_eq!(size(1024), "1,00 KB");
        assert_eq!(size(1536), "1,50 KB");
        assert_eq!(size(10 * 1024 * 1024 + 1), "10,0 MB");
        assert_eq!(size(500 * 1024 * 1024 * 1024), "500 GB");
    }

    #[test]
    fn relative_and_formats() {
        let now = 1_800_000_000_000i64;
        assert_eq!(datetime_with(now - 10_000, DateStyle::Relative, now, false), "az önce");
        assert_eq!(datetime_with(now - 5 * 60_000, DateStyle::Relative, now, false), "5 dakika önce");
        assert_eq!(datetime_with(now - 3 * 3_600_000, DateStyle::Relative, now, true), "3 h ago");
        assert_eq!(datetime_with(now - 2 * 86_400_000, DateStyle::Relative, now, false), "2 gün önce");
        assert!(datetime_with(now - 30 * 86_400_000, DateStyle::Relative, now, false).contains('.'));
        assert_eq!(datetime_with(now, DateStyle::Universal, now, false).len(), 16);
        assert_eq!(size_with(1500, false, true), "1,50 KB");
        assert_eq!(size_with(1500, false, false), "1,46 KB");
    }

    #[test]
    fn filetime() {
        // 2000-01-01T00:00:00Z
        assert_eq!(filetime_to_unix_ms(125_911_584_000_000_000), 946_684_800_000);
        assert_eq!(filetime_to_unix_ms(0), 0);
    }
}
