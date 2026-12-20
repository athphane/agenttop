//! Number, time and path formatting for display.

use chrono::{Local, TimeZone};

pub fn age(now: i64, t: i64) -> String {
    if t == 0 {
        return "—".into();
    }
    let n = (now - t).max(0);
    if n < 60 {
        format!("{n}s")
    } else if n < 3600 {
        format!("{}m", n / 60)
    } else if n < 86400 {
        format!("{}h", n / 3600)
    } else {
        format!("{}d", n / 86400)
    }
}

pub fn count(n: Option<i64>) -> String {
    match n {
        None => "—".into(),
        Some(n) if n >= 1_000_000 => format!("{:.2}M", n as f64 / 1e6),
        Some(n) if n >= 1000 => format!("{:.1}k", n as f64 / 1000.0),
        Some(n) => n.to_string(),
    }
}

pub fn mem(n: u64) -> String {
    if n >= 1000 << 20 {
        format!("{:.2} GiB", n as f64 / (1u64 << 30) as f64)
    } else {
        format!("{:.1} MiB", n as f64 / (1u64 << 20) as f64)
    }
}

pub fn clock(t: i64, pattern: &str) -> String {
    Local
        .timestamp_opt(t, 0)
        .single()
        .map_or_else(String::new, |d| d.format(pattern).to_string())
}

pub fn hms(t: i64) -> String {
    clock(t, "%H:%M:%S")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(age(100, 0), "—");
        assert_eq!(age(100, 40), "1m");
        assert_eq!(count(Some(250)), "250");
        assert_eq!(count(Some(18_400)), "18.4k");
        assert_eq!(count(Some(2_500_000)), "2.50M");
        assert_eq!(mem(3 << 20), "3.0 MiB");
    }
}
