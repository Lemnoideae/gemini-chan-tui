//! Filesystem timestamp conversion matching Node's millisecond-number calculation.
use std::time::{SystemTime, UNIX_EPOCH};
#[expect(
    clippy::cast_precision_loss,
    reason = "Node converts filesystem timestamps to IEEE-754 numbers"
)]
pub(crate) fn node_mtime_ms(time: SystemTime) -> f64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => {
            duration.as_secs() as f64 * 1000.0 + f64::from(duration.subsec_nanos()) / 1_000_000.0
        }
        Err(error) => {
            let duration = error.duration();
            let seconds = duration.as_secs() as f64;
            let nanos = duration.subsec_nanos();
            if nanos == 0 {
                -seconds * 1000.0
            } else {
                (-seconds - 1.0) * 1000.0 + f64::from(1_000_000_000 - nanos) / 1_000_000.0
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn timestamp_should_match_node_split_seconds_rounding() {
        let t = UNIX_EPOCH + Duration::new(1_796_990_169, 48_813_142);
        assert_eq!(node_mtime_ms(t), 1_796_990_169_048.813_2);
        assert_ne!(
            node_mtime_ms(t),
            t.duration_since(UNIX_EPOCH).unwrap().as_secs_f64() * 1000.0
        );
    }
}
