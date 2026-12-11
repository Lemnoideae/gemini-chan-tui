//! Experimental date components, derived from V8 dateparser.{h,cc}.
//! Copyright 2011 and 2014 the V8 project authors; see `LICENSE.v8`.
//! Not yet connected to the production parser.

#[derive(Default)]
pub(super) struct Day {
    parts: Vec<i32>,
    pub(super) named_month: Option<i32>,
    pub(super) iso: bool,
}

impl Day {
    pub(super) fn add(&mut self, n: i32) -> bool {
        if self.parts.len() == 3 {
            return false;
        }
        self.parts.push(n);
        true
    }
    pub(super) fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }
    pub(super) fn finish(&self) -> Option<(i32, u32, u32)> {
        if self.is_empty() {
            return None;
        }
        let mut p = [1; 3];
        p[..self.parts.len()].copy_from_slice(&self.parts);
        let is_day = |n| (1..=31).contains(&n);
        let (mut year, month, day) = if let Some(month) = self.named_month {
            if is_day(p[0]) {
                (p[1], month, p[0])
            } else {
                (p[0], month, p[1])
            }
        } else if self.iso || !is_day(p[0]) {
            (p[0], p[1], p[2])
        } else {
            (p[2], p[0], p[1])
        };
        if !self.iso {
            year = match year {
                0..=49 => year + 2000,
                50..=99 => year + 1900,
                _ => year,
            };
        }
        if !(1..=12).contains(&month) || !is_day(day) {
            return None;
        }
        Some((year, u32::try_from(month).ok()?, u32::try_from(day).ok()?))
    }
}

#[derive(Default)]
pub(super) struct Time {
    parts: Vec<i32>,
    pub(super) hour_offset: Option<i32>,
}
impl Time {
    pub(super) fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }
    pub(super) fn expecting(&self, n: i32) -> bool {
        match self.parts.len() {
            1 | 2 => (0..=59).contains(&n),
            3 => (0..=999).contains(&n),
            _ => false,
        }
    }
    pub(super) fn add(&mut self, n: i32) -> bool {
        if self.parts.len() == 4 {
            return false;
        }
        self.parts.push(n);
        true
    }
    pub(super) fn add_final(&mut self, n: i32) -> bool {
        if !self.add(n) {
            return false;
        }
        self.parts.resize(4, 0);
        true
    }
    pub(super) fn finish(&self) -> Option<[i32; 4]> {
        let mut p = [0; 4];
        p[..self.parts.len()].copy_from_slice(&self.parts);
        if let Some(offset) = self.hour_offset {
            if !(0..=12).contains(&p[0]) {
                return None;
            }
            p[0] = p[0] % 12 + offset;
        }
        let valid = (0..=23).contains(&p[0])
            && (0..=59).contains(&p[1])
            && (0..=59).contains(&p[2])
            && (0..=999).contains(&p[3]);
        if valid || p == [24, 0, 0, 0] {
            Some(p)
        } else {
            None
        }
    }
}

#[derive(Default)]
pub(super) struct Zone {
    pub(super) sign: Option<i32>,
    pub(super) hour: Option<u32>,
    pub(super) minute: Option<u32>,
}
impl Zone {
    pub(super) fn set(&mut self, hours: i32) {
        self.sign = Some(if hours < 0 { -1 } else { 1 });
        self.hour = Some(hours.unsigned_abs());
        self.minute = Some(0);
    }
    pub(super) fn is_empty(&self) -> bool {
        self.hour.is_none()
    }
    pub(super) fn is_utc(&self) -> bool {
        self.hour == Some(0) && self.minute == Some(0)
    }
    pub(super) fn expecting(&self, n: i32) -> bool {
        self.hour.is_some() && self.minute.is_none() && (0..=59).contains(&n)
    }
    // Err = invalid; Ok(None) = no explicit offset.
    pub(super) fn finish(&self) -> Result<Option<i32>, ()> {
        let Some(sign) = self.sign else {
            return Ok(None);
        };
        let seconds = self
            .hour
            .unwrap_or(0)
            .wrapping_mul(3600)
            .wrapping_add(self.minute.unwrap_or(0).wrapping_mul(60));
        Ok(Some(i32::try_from(seconds).map_err(|_| ())? * sign))
    }
}

#[cfg(test)]
mod tests {
    use super::{Day, Time, Zone};
    #[test]
    fn day_defaults_orders_and_validates_components() {
        let mut d = Day::default();
        assert!(d.is_empty());
        assert_eq!(d.finish(), None);
        assert!(d.add(2024));
        assert_eq!(d.finish(), Some((2024, 1, 1)));
        d.named_month = Some(3);
        assert_eq!(d.finish(), Some((2024, 3, 1)));
        assert!(d.add(31));
        assert!(d.add(2099));
        assert!(!d.add(4));
        assert_eq!(d.finish(), Some((2024, 3, 31)));
        let mut d = Day::default();
        assert!(d.add(1));
        assert!(d.add(2));
        assert!(d.add(49));
        assert_eq!(d.finish(), Some((2049, 1, 2)));
        d.iso = true;
        assert_eq!(d.finish(), None);
        let mut d = Day {
            iso: true,
            ..Day::default()
        };
        assert!(d.add(1));
        assert_eq!(d.finish(), Some((1, 1, 1)));
        // Node v26.10.0: Date.parse("1/1/2024 January") => 2001-01-01 UTC.
        let mut named = Day {
            named_month: Some(1),
            ..Day::default()
        };
        assert!(named.add(1));
        assert!(named.add(1));
        assert!(named.add(2024));
        assert_eq!(named.finish(), Some((2001, 1, 1)));
    }
    #[test]
    fn time_meridiem_and_finalization() {
        let mut t = Time::default();
        assert!(t.is_empty());
        assert_eq!(t.finish(), Some([0, 0, 0, 0]));
        assert!(t.add(12));
        assert!(t.expecting(59));
        assert!(!t.expecting(60));
        assert!(t.add_final(34));
        assert!(!t.add(3));
        t.hour_offset = Some(12);
        assert_eq!(t.finish(), Some([12, 34, 0, 0]));
        t.hour_offset = Some(0);
        assert_eq!(t.finish(), Some([0, 34, 0, 0]));
        let mut t = Time::default();
        assert!(t.add(24));
        assert_eq!(t.finish(), Some([24, 0, 0, 0]));
        assert!(t.add(1));
        assert_eq!(t.finish(), None);
    }
    #[test]
    fn timezone_tracks_absolute_minutes_and_unsigned_overflow() {
        let mut z = Zone::default();
        assert!(z.is_empty());
        assert_eq!(z.finish(), Ok(None));
        z.set(0);
        assert!(!z.is_empty());
        assert!(z.is_utc());
        z.sign = Some(-1);
        z.hour = Some(5);
        z.minute = None;
        assert!(z.expecting(30));
        assert!(!z.expecting(60));
        z.minute = Some(30);
        assert_eq!(z.finish(), Ok(Some(-19_800)));
        z.hour = Some(1_000_000);
        z.minute = Some(0);
        assert_eq!(z.finish(), Err(()));
    }
}
