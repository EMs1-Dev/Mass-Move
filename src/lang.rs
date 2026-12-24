//! Italian on Italian systems, English everywhere else.

use std::sync::OnceLock;

pub fn italian() -> bool {
    static ITALIAN: OnceLock<bool> = OnceLock::new();
    // The tests look for the Italian words.
    *ITALIAN.get_or_init(|| cfg!(test) || sys_locale::get_locale().is_some_and(|l| l.to_lowercase().starts_with("it")))
}

pub fn tr(it: &'static str, en: &'static str) -> &'static str {
    if italian() { it } else { en }
}

/// "1 file", "12.345 file" / "1 file", "12,345 files"
pub fn files(n: usize) -> String {
    format!("{} {}", number(n), if n == 1 { "file" } else { tr("file", "files") })
}

pub fn folders(n: usize) -> String {
    format!("{} {}", number(n), if n == 1 { tr("cartella", "folder") } else { tr("cartelle", "folders") })
}

pub fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(if italian() { '.' } else { ',' });
        }
        out.push(d);
    }
    out
}

pub fn size(bytes: u64) -> String {
    let mut v = bytes as f64;
    let mut unit = "B";
    for next in ["KB", "MB", "GB", "TB"] {
        if v < 1000.0 {
            break;
        }
        v /= 1000.0;
        unit = next;
    }
    let s = if unit == "B" || v >= 100.0 { format!("{v:.0} {unit}") } else { format!("{v:.1} {unit}") };
    if italian() { s.replace('.', ",") } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_well() {
        assert_eq!(files(1), "1 file");
        assert_eq!(number(999), "999");
        assert_eq!(number(1234567), "1.234.567");
        assert_eq!(size(12), "12 B");
        assert_eq!(size(4_230_000_000), "4,2 GB");
    }
}
