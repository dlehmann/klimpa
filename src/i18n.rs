//! Translation of strings built in Rust. Texts in `.slint` files use `@tr()`
//! and the gettext catalogs in `lang/` instead.

use std::sync::atomic::{AtomicBool, Ordering};

static GERMAN: AtomicBool = AtomicBool::new(true);

pub fn set_language(lang: &str) {
    GERMAN.store(lang == "de", Ordering::Relaxed);
    if let Err(e) = slint::select_bundled_translation(lang) {
        eprintln!("translation '{lang}' not available: {e}");
    }
}

/// Picks the English or German variant.
pub fn tr(en: &str, de: &str) -> String {
    if GERMAN.load(Ordering::Relaxed) { de.to_string() } else { en.to_string() }
}

pub fn is_german() -> bool {
    GERMAN.load(Ordering::Relaxed)
}

/// Formats a number with thousands separators, e.g. "10.000" (German) or "10,000".
pub fn thousands(n: u32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(if is_german() { '.' } else { ',' });
        }
        out.push(c);
    }
    out
}

/// Formats a byte size, e.g. "1,2 GB" (German) or "1.2 GB".
pub fn size(bytes: u64) -> String {
    let (value, unit) = if bytes >= 1 << 30 {
        (bytes as f64 / (1u64 << 30) as f64, "GB")
    } else {
        (bytes as f64 / (1u64 << 20) as f64, "MB")
    };
    let s = if value >= 100.0 { format!("{value:.0}") } else { format!("{value:.1}") };
    let s = if is_german() { s.replace('.', ",") } else { s };
    format!("{s} {unit}")
}

/// Formats seconds as "m:ss" or "h:mm:ss".
pub fn duration(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}
