//! Human-readable output.

pub use crate::platform::{day_start, time};

/// Strips control characters, so names from devices and phones cannot drive
/// the terminal.
pub fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

pub fn table(head: &[&str], rows: &[Vec<String>]) {
    let mut width: Vec<usize> = head.iter().map(|h| h.len()).collect();
    for r in rows {
        for (w, c) in width.iter_mut().zip(r) {
            *w = (*w).max(c.chars().count());
        }
    }
    let line = |cells: Vec<String>| {
        let joined: Vec<String> = cells.iter().zip(&width).map(|(c, w)| format!("{c:<w$}")).collect();
        println!("{}", joined.join("  ").trim_end());
    };
    line(head.iter().map(|s| s.to_string()).collect());
    for r in rows {
        line(r.iter().map(|c| clean(c)).collect());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_validated() {
        assert!(day_start("2026-12-25").is_some());
        for bad in ["2026-02-30", "2026-13-01", "today", "2026-1", "2026-01-01-01"] {
            assert!(day_start(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn control_characters_are_removed() {
        assert_eq!(clean("a\u{1b}[2Jb\n"), "a[2Jb");
    }
}
