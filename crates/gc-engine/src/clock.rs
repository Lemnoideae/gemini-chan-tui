//! Local calendar conversion and JavaScript ISO timestamp formatting.

/// A calendar instant. The `valid` flag is false for invalid JavaScript dates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Calendar {
    /// Whether the timestamp passed JavaScript's `TimeClip` operation.
    pub valid: bool,
    /// Proleptic Gregorian year, including zero and negative years.
    pub year: i32,
    /// Month, in the range 1 through 12.
    pub month: u8,
    /// Day of month, in the range 1 through 31.
    pub day: u8,
    /// Hour, in the range 0 through 23.
    pub hour: u8,
    /// Minute, in the range 0 through 59.
    pub minute: u8,
    /// Second, in the range 0 through 59.
    pub second: u8,
    /// Millisecond, in the range 0 through 999.
    pub millisecond: u16,
    /// Sunday is zero, as in JavaScript's `getDay`.
    pub weekday: u8,
}

const INVALID: Calendar = Calendar {
    valid: false,
    year: 0,
    month: 0,
    day: 0,
    hour: 0,
    minute: 0,
    second: 0,
    millisecond: 0,
    weekday: 0,
};

#[expect(
    clippy::cast_possible_truncation,
    reason = "TimeClip bounds all casts and truncates fractional milliseconds"
)]
fn clip(milliseconds: f64) -> Option<i64> {
    (milliseconds.is_finite() && milliseconds.abs() <= 8_640_000_000_000_000.0)
        .then_some(milliseconds as i64)
}

// Inverse proleptic Gregorian civil-date conversion, using Euclidean eras.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "TimeClip bounds years and the calculated components are nonnegative"
)]
fn utc_calendar(ms: i64) -> Calendar {
    let days = ms.div_euclid(86_400_000);
    let time = ms.rem_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    Calendar {
        valid: true,
        year: year as i32,
        month: month as u8,
        day: day as u8,
        hour: (time / 3_600_000) as u8,
        minute: ((time / 60_000) % 60) as u8,
        second: ((time / 1_000) % 60) as u8,
        millisecond: (time % 1_000) as u16,
        weekday: (days + 4).rem_euclid(7) as u8,
    }
}

/// Indicates that a number cannot be represented by a JavaScript `Date`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidTimeValue;
impl std::fmt::Display for InvalidTimeValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Invalid time value")
    }
}
impl std::error::Error for InvalidTimeValue {}

/// Formats a time-clipped epoch millisecond value like `Date.prototype.toISOString`.
///
/// # Errors
/// Returns [`InvalidTimeValue`] for non-finite or out-of-TimeClip-range values.
pub fn to_iso_string(milliseconds: f64) -> Result<String, InvalidTimeValue> {
    let c = utc_calendar(clip(milliseconds).ok_or(InvalidTimeValue)?);
    let year = if (0..=9999).contains(&c.year) {
        format!("{:04}", c.year)
    } else if c.year < 0 {
        format!("-{:06}", -c.year)
    } else {
        format!("+{:06}", c.year)
    };
    Ok(format!(
        "{}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        year, c.month, c.day, c.hour, c.minute, c.second, c.millisecond
    ))
}

/// Time zone used to interpret engine timestamps for local routines.
#[derive(Clone, Debug)]
pub struct LocalClock {
    zone: jiff::tz::TimeZone,
}
impl LocalClock {
    /// Creates a clock using Jiff's system time zone, including `TZ` handling.
    #[must_use]
    pub fn system() -> Self {
        Self {
            zone: jiff::tz::TimeZone::system(),
        }
    }
    /// Creates a clock from an explicitly selected time zone.
    #[must_use]
    pub const fn new(zone: jiff::tz::TimeZone) -> Self {
        Self { zone }
    }
    /// Converts a JS timestamp to local fields. Outside Jiff's range UTC fields are used.
    /// Invalid `TimeClip` inputs produce a calendar with `valid` false.
    #[must_use]
    #[expect(
        clippy::cast_sign_loss,
        reason = "Jiff calendar component ranges are nonnegative and bounded"
    )]
    pub fn at(&self, milliseconds: f64) -> Calendar {
        let Some(ms) = clip(milliseconds) else {
            return INVALID;
        };
        let Ok(timestamp) = jiff::Timestamp::from_millisecond(ms) else {
            return utc_calendar(ms);
        };
        let z = timestamp.to_zoned_datetime(self.zone.clone());
        Calendar {
            valid: true,
            year: i32::from(z.year()),
            month: z.month() as u8,
            day: z.day() as u8,
            hour: z.hour() as u8,
            minute: z.minute() as u8,
            second: z.second() as u8,
            millisecond: z.millisecond() as u16,
            weekday: z.weekday().to_sunday_zero_offset() as u8,
        }
    }
    /// First future local routine boundary or timezone transition, in epoch milliseconds.
    ///
    /// A zone transition is offered even if it does not alter the routine; the caller
    /// must then recalculate using the new offset. This also handles skipped and repeated
    /// local times without constructing an ambiguous civil timestamp.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "JavaScript timestamps use f64 milliseconds"
    )]
    pub fn next_routine_boundary(&self, milliseconds: f64) -> Option<f64> {
        let ms = clip(milliseconds)?;
        let c = self.at(milliseconds);
        let minute = u32::from(c.hour) * 60 + u32::from(c.minute);
        let next = [240_u32, 360, 660, 690, 841, 1020, 1320, 1440]
            .into_iter()
            .find(|boundary| *boundary > minute)?;
        let elapsed = i64::from(c.second) * 1000 + i64::from(c.millisecond);
        let candidate = ms.checked_add(i64::from(next - minute) * 60_000 - elapsed)?;
        let transition = jiff::Timestamp::from_millisecond(ms).ok().and_then(|ts| {
            self.zone
                .following(ts)
                .next()
                .map(|t| t.timestamp().as_millisecond())
        });
        Some(transition.map_or(candidate, |at| at.min(candidate)) as f64)
    }
    /// The clock's time zone.
    #[must_use]
    pub const fn zone(&self) -> &jiff::tz::TimeZone {
        &self.zone
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_clock_should_fallback_to_utc_when_outside_jiff_range() {
        let tz = jiff::tz::TimeZone::get("America/New_York").unwrap();
        let c = LocalClock::new(tz).at(253_402_300_800_000.0);
        assert_eq!(
            (c.year, c.month, c.day, c.hour, c.weekday),
            (10000, 1, 1, 0, 6)
        );
    }
}
