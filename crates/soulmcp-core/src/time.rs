//! Times as files and answers have them: `2026-12-25T10:00:00Z`.

use soulkit::span;

const DAY: u64 = 86_400;

/// Seconds since 1970 as text.
///
/// The day of a number follows Howard Hinnant's paper "chrono-Compatible Low-Level Date
/// Algorithms", as does [`parse`].
pub fn text(seconds: u64) -> String {
    let (days, rest) = (seconds / DAY, seconds % DAY);
    let from_march = days + 719_468;
    let era = from_march / 146_097;
    let of_era = from_march % 146_097;
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year + era * 400 + u64::from(month <= 2);
    let (hour, minute, second) = (rest / 3600, rest % 3600 / 60, rest % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// The day alone: `2026-12-25`.
pub fn day(seconds: u64) -> String {
    let mut text = text(seconds);
    text.truncate(text.find('T').unwrap_or(text.len()));
    text
}

/// Reads such a text, or a day alone, which means its beginning.
pub fn parse(text: &str) -> Option<u64> {
    let (date, time) = match text.strip_suffix('Z') {
        Some(text) => text.split_once('T')?,
        None => (text, "00:00:00"),
    };
    let [year, month, day] = numbers(date, '-')?;
    let [hour, minute, second] = numbers(time, ':')?;
    let is_real = (1970..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && (hour < 24 && minute < 60 && second < 60);
    if !is_real {
        return None;
    }
    let year = year - u64::from(month <= 2);
    let (era, of_era) = (year / 400, year % 400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    let seconds = (days.checked_sub(719_468)?) * DAY + hour * 3600 + minute * 60 + second;
    // The 31st of a month without one would be a day of the next.
    self::text(seconds).starts_with(date).then_some(seconds)
}

/// Reads a time as an agent gives it: one like those in answers, or how long ago: `90s`, `2h`,
/// `1d12h`.
pub fn back(text: &str, now: u64) -> Option<u64> {
    let mut count = text.to_owned();
    let unit = count.pop()?;
    // Agents write `2 h` and `+2h` as well.
    let count = count.trim().trim_start_matches('+');
    match span::read(&format!("{count}{unit}")) {
        Ok(ago) => Some(now.saturating_sub(ago.as_secs())),
        Err(_) => parse(text),
    }
}

fn numbers(text: &str, between: char) -> Option<[u64; 3]> {
    let mut parts = text.split(between).map(|part| {
        let is_number = part.len() >= 2 && part.bytes().all(|b| b.is_ascii_digit());
        is_number.then(|| part.parse().ok())?
    });
    let numbers = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_come_back() {
        for (seconds, expected) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_399, "2000-02-28T23:59:59Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_798_192_800, "2026-12-25T10:00:00Z"),
        ] {
            assert_eq!(text(seconds), expected);
        }
        for day in 0..60_000 {
            let seconds = day * DAY + day;
            assert_eq!(parse(&text(seconds)), Some(seconds));
        }
        assert_eq!(parse("2026-12-25"), parse("2026-12-25T00:00:00Z"));
        for wrong in [
            "",
            "2026",
            "2026-02-30",
            "2026-13-01",
            "2026-1-1",
            "2026-01-01T24:00:00Z",
        ] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_time_can_be_so_long_ago() {
        assert_eq!(back("90s", 100), Some(10));
        assert_eq!(back("2h", 10_000), Some(2800));
        assert_eq!(back("1d", 5), Some(0));
        assert_eq!(back("1h30m", 10_000), Some(4600));
        assert_eq!(back("2w", 1_209_607), Some(7));
        assert_eq!(back("9999999999999999999d", 5), Some(0));
        assert_eq!(back(" 2 h", 10_000), Some(2800));
        assert_eq!(back("+2h", 10_000), Some(2800));
        assert_eq!(back("1970-01-01T00:00:07Z", 5), Some(7));
        for wrong in ["", "h", "2", "2ä", "2mo", "-2h"] {
            assert_eq!(back(wrong, 5), None, "{wrong}");
        }
    }
}
