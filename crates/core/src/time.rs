//! Dates, en millisecondes depuis 1970 : juste ce qu'il faut pour les journaux et les profils.

use std::time::{SystemTime, UNIX_EPOCH};

const DAY: i64 = 86_400_000;

pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_millis() as u64)
}

/// Jours depuis 1970 (algorithme « days from civil » de Howard Hinnant).
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// Année, mois et jour, en temps universel.
pub fn date(time: u64) -> (i64, u32, u32) {
    let z = time as i64 / DAY + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z.rem_euclid(146_097);
    let years = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * years + years / 4 - years / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = years + era * 400 + i64::from(month <= 2);
    (year, month as u32, day as u32)
}

/// Début d'une ligne de journal : `2025-01-01 12:00:00.123 +01:00|…`. Le décalage peut manquer.
pub fn log_time(line: &str) -> Option<u64> {
    let stamp = line.split('|').next()?;
    let mut parts = stamp.split_whitespace();
    let numbers = |text: &str, mark: char| -> Option<Vec<i64>> {
        text.split(mark).map(|n| n.parse().ok()).collect()
    };
    let &[year, month, day] = numbers(parts.next()?, '-')?.as_slice() else {
        return None;
    };
    let clock = parts.next()?;
    let (clock, fraction) = clock.split_once('.').unwrap_or((clock, "0"));
    let &[hour, minute, second] = numbers(clock, ':')?.as_slice() else {
        return None;
    };
    if !(1970..3000).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let millis: i64 = format!("{fraction:0<3}").get(..3)?.parse().ok()?;
    let offset = match parts.next() {
        Some(zone) => {
            let &[hours, minutes] = numbers(zone.get(1..)?, ':')?.as_slice() else {
                return None;
            };
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            sign * (hours * 60 + minutes)
        }
        None => 0,
    };
    let minutes = hour * 60 + minute - offset;
    let time = days(year, month, day) * DAY + (minutes * 60 + second) * 1000 + millis;
    u64::try_from(time).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_times() {
        assert_eq!(log_time("1970-01-02 00:00:00.5|x"), Some(86_400_500));
        let winter = log_time("2025-01-01 12:00:00.123 +01:00|0.16|Info|x");
        assert_eq!(winter, Some(1_735_729_200_123));
        assert_eq!(log_time("2025-01-01 11:00:00.123|x"), winter);
        assert_eq!(log_time("2025-01-01 06:00:00.123 -05:00|x"), winter);
        for bad in [
            "",
            "{",
            "2025-01-01",
            "2025-99-01 00:00:00|",
            "a b c|",
            "é é é",
        ] {
            assert_eq!(log_time(bad), None, "{bad}");
        }
    }

    #[test]
    fn dates() {
        assert_eq!(date(0), (1970, 1, 1));
        let day = |line| date(log_time(line).unwrap());
        assert_eq!(day("2024-02-29 23:59:59|"), (2024, 2, 29));
        assert_eq!(day("2026-12-31 00:00:00|"), (2026, 12, 31));
    }
}
