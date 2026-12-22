//! Portable quarantine policy. Expiration only marks a batch for explicit review.
use std::io;

pub const DEFAULT_DAYS: u32 = 30;

pub fn parse_days(days: &str) -> io::Result<u32> {
    days.trim()
        .parse::<u32>()
        .ok()
        .filter(|d| (1..=3650).contains(d))
        .ok_or_else(|| io::Error::other("保留期应为 1 到 3650 之间的整数天数"))
}

pub fn expired(created: u64, now: u64, days: u32) -> bool {
    days != 0 && now.saturating_sub(created) > u64::from(days) * 86_400
}

#[cfg(any(windows, test))]
pub(crate) fn valid_id(id: &str) -> bool {
    id.len() <= 40
        && id.split_once('-').is_some_and(|(n, pid)| {
            [n, pid]
                .iter()
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_cannot_accidentally_imply_immediate_deletion() {
        for invalid in ["", "0", "1.5", "3651", "-1", "99999999999999999999"] {
            assert!(parse_days(invalid).is_err());
        }
        assert_eq!(parse_days(" 30 ").unwrap(), DEFAULT_DAYS);
        assert!(!expired(99, 98, 30));
        assert!(!expired(99, 99 + 86_400, 1));
        assert!(expired(99, 100 + 86_400, 1));
        assert!(!expired(0, u64::MAX, 0));
    }

    #[test]
    fn only_generated_batch_names_are_accepted() {
        for id in [
            "",
            "1",
            "..",
            "12-",
            "1-2-3",
            r"1-1\file",
            "A:1-2",
            "-9",
            "1-2/../3",
        ] {
            assert!(!valid_id(id));
        }
        assert!(valid_id("1234567890123456789-123"));
    }
}
