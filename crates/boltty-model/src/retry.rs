//! Retries after a provider says "too many requests": which refusals are tried again, how long to wait, and the wait
//! itself, which a cancel ends at once.
//!
//! A 429 or 529 is retried. The wait is the reply's `retry-after` (seconds, or an HTTP date) when it has one, else 1,
//! 2, 4 and 8 seconds with up to 25 percent added at random. A wait over [`LONGEST_WAIT`] is not waited: the user
//! gets the number and a Retry button instead. Anthropic's spend limit (`enforced_spend_limit_reached`) is never
//! retried, since it holds until the account's access resumes; neither is any other status.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::{Cancel, faults};

/// The longest wait Boltty sits through by itself.
pub const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// The retries when the user set none (`ai_retry_max`).
pub const DEFAULT_RETRIES: u32 = 4;

/// What to do about a refused request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Wait this long, then send the request again.
    Retry(Duration),
    /// The provider asks for a wait longer than [`LONGEST_WAIT`]: say so and stop.
    TooLong(Duration),
    /// Not a refusal that a retry helps.
    Stop,
}

/// The verdict on a reply of `status` after `retries` earlier retries of the same request, with at most `max` in all.
/// `retry_after` is the header's value, `body` the reply's text (for the spend limit), `now` the time to read an HTTP
/// date against and `jitter` a number from 0 to 1 that picks the random part.
pub fn verdict(
    status: u16,
    retry_after: Option<&str>,
    body: &str,
    retries: u32,
    max: u32,
    now: SystemTime,
    jitter: f64,
) -> Verdict {
    // The planted `unauthorized-retried` retries a 401, and `spend-limit-retried` the spend limit.
    let retried = matches!(status, 429 | 529) || (status == 401 && faults::planted("unauthorized-retried"));
    let spend = body.contains("enforced_spend_limit_reached") && !faults::planted("spend-limit-retried");
    if !retried || spend {
        return Verdict::Stop;
    }
    if retries >= max && !faults::planted("retry-unbounded") {
        return Verdict::Stop;
    }
    let asked = retry_after.and_then(|value| parse_retry_after(value, now));
    if let Some(wait) = asked.filter(|_| !faults::planted("retry-after-ignored")) {
        let long = wait > LONGEST_WAIT && !faults::planted("long-wait-waited");
        return if long { Verdict::TooLong(wait) } else { Verdict::Retry(wait) };
    }
    if faults::planted("retry-no-backoff") {
        return Verdict::Retry(Duration::ZERO);
    }
    let base = 1u64 << retries.min(16);
    let extra = jitter.clamp(0.0, 1.0) * 0.25;
    Verdict::Retry(Duration::from_secs_f64(base as f64 * (1.0 + extra)))
}

/// A `retry-after` value as a wait from `now`: whole or decimal seconds, or an HTTP date (`Wed, 21 Oct 2026 07:28:00
/// GMT`), a past date being no wait. None for anything else.
pub fn parse_retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    let value = value.trim();
    if let Ok(seconds) = value.parse::<f64>() {
        return (seconds.is_finite() && seconds >= 0.0).then(|| Duration::from_secs_f64(seconds.min(86_400.0 * 365.0)));
    }
    let at = http_date(value)?;
    Some(at.duration_since(now).unwrap_or(Duration::ZERO))
}

/// An IMF-fixdate (RFC 9110 5.6.7), the form servers send: `Sun, 06 Nov 1994 08:49:37 GMT`.
fn http_date(value: &str) -> Option<SystemTime> {
    let rest = value.split_once(", ")?.1;
    let parts: Vec<&str> = rest.split(' ').collect();
    let [day, month, year, time, "GMT"] = parts.as_slice() else { return None };
    let day: u32 = day.parse().ok()?;
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        .iter()
        .position(|name| name == month)? as u32
        + 1;
    let year: i64 = year.parse().ok()?;
    let clock: Vec<u64> = time.split(':').map(str::parse).collect::<Result<_, _>>().ok()?;
    let [hour, minute, second] = clock.as_slice() else { return None };
    if !(1..=31).contains(&day) || *hour > 23 || *minute > 59 || *second > 60 {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let seconds = days.checked_mul(86_400)? + (*hour * 3600 + *minute * 60 + *second) as i64;
    u64::try_from(seconds).ok().map(|seconds| UNIX_EPOCH + Duration::from_secs(seconds))
}

/// Days from 1970-01-01 to a date of the proleptic Gregorian calendar (Howard Hinnant's algorithm).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let month = i64::from(month);
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

/// A number from 0 to 1 for the random part of a wait: the clock's nanoseconds, which is random enough to keep
/// several clients from retrying in step.
pub fn jitter() -> f64 {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    f64::from(nanos % 1_000_000) / 1_000_000.0
}

/// Waits `wait`, telling `on_second` the whole seconds left each time that number changes (first at once). False when
/// `cancel` ended it, which it does within 50 ms.
pub fn wait(wait: Duration, cancel: &Cancel, on_second: &mut dyn FnMut(u64)) -> bool {
    let end = Instant::now() + wait;
    let mut shown = None;
    // The planted `cancel-during-wait-ignored` sits the wait out whatever the cancel says.
    let ignore = faults::planted("cancel-during-wait-ignored");
    loop {
        if cancel.is_cancelled() && !ignore {
            return false;
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return true;
        }
        let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
        if shown != Some(seconds) {
            shown = Some(seconds);
            on_second(seconds);
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn a_retry_after_header_sets_the_wait() {
        let now = at(1_000);
        assert_eq!(verdict(429, Some("2"), "", 0, 4, now, 0.9), Verdict::Retry(Duration::from_secs(2)));
        assert_eq!(verdict(529, Some(" 1.5 "), "", 0, 4, now, 0.0), Verdict::Retry(Duration::from_millis(1500)));
        assert_eq!(verdict(429, Some("90"), "", 0, 4, now, 0.0), Verdict::TooLong(Duration::from_secs(90)));
        assert_eq!(verdict(429, Some("60"), "", 0, 4, now, 0.0), Verdict::Retry(Duration::from_secs(60)));
        // 1994-11-06 08:49:37 is 784111777.
        let date = "Sun, 06 Nov 1994 08:49:37 GMT";
        assert_eq!(parse_retry_after(date, at(784_111_775)), Some(Duration::from_secs(2)));
        assert_eq!(parse_retry_after(date, at(784_111_800)), Some(Duration::ZERO));
        assert_eq!(parse_retry_after("soon", at(0)), None);
        assert_eq!(parse_retry_after("-1", at(0)), None);
    }

    #[test]
    fn without_a_header_the_waits_double_with_jitter() {
        let waits: Vec<Verdict> = (0..4).map(|n| verdict(429, None, "", n, 4, at(0), 0.0)).collect();
        assert_eq!(waits, [1, 2, 4, 8].map(|s| Verdict::Retry(Duration::from_secs(s))));
        assert_eq!(verdict(429, None, "", 2, 4, at(0), 1.0), Verdict::Retry(Duration::from_secs(5)));
        assert_eq!(verdict(429, None, "", 4, 4, at(0), 0.0), Verdict::Stop);
        assert_eq!(verdict(429, Some("1"), "", 0, 0, at(0), 0.0), Verdict::Stop);
    }

    #[test]
    fn only_rate_limits_are_retried() {
        let spend = r#"{"type":"error","error":{"type":"rate_limit_error","message":"enforced_spend_limit_reached"}}"#;
        assert_eq!(verdict(429, None, spend, 0, 4, at(0), 0.0), Verdict::Stop);
        for status in [400, 401, 403, 404, 500, 503] {
            assert_eq!(verdict(status, Some("1"), "", 0, 4, at(0), 0.0), Verdict::Stop);
        }
    }

    #[test]
    fn a_cancel_ends_the_wait() {
        let cancel = Cancel::default();
        cancel.cancel();
        let mut seconds = Vec::new();
        assert!(!wait(Duration::from_secs(5), &cancel, &mut |s| seconds.push(s)));
        let mut seconds = Vec::new();
        assert!(wait(Duration::from_millis(120), &Cancel::default(), &mut |s| seconds.push(s)));
        assert_eq!(seconds, [1]);
    }
}
