//! Local-time interface; conversion and DST behavior are implemented in WP-B.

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
    /// The clock's time zone.
    #[must_use]
    pub const fn zone(&self) -> &jiff::tz::TimeZone {
        &self.zone
    }
}
