//! Quote throttling without owning an event loop.
/// Minimum duration of a visible quote.
pub const MIN_DISPLAY_MS: f64 = 5000.0;
/// Default duration of a bubble.
pub const BUBBLE_DURATION_MS: f64 = 6200.0;
/// Remaining display duration, including the upstream minimum.
#[must_use]
pub fn bubble_remaining(expires_at: f64, now: f64) -> f64 {
    if expires_at > now {
        MIN_DISPLAY_MS.max(expires_at - now)
    } else {
        0.0
    }
}
/// A timer-neutral implementation of the quote throttle.
#[derive(Clone, Debug)]
pub struct QuoteThrottle<T> {
    unlock_at: f64,
    pending: Option<T>,
    deadline: Option<f64>,
}
impl<T> Default for QuoteThrottle<T> {
    fn default() -> Self {
        Self {
            unlock_at: f64::NEG_INFINITY,
            pending: None,
            deadline: None,
        }
    }
}
impl<T> QuoteThrottle<T> {
    /// When a pending timer must next be flushed.
    #[must_use]
    pub const fn deadline(&self) -> Option<f64> {
        self.deadline
    }
    /// Cancel any queued quote and timer.
    pub fn discard_pending(&mut self) {
        self.pending = None;
        self.deadline = None;
    }
    /// Cancel and unlock immediately.
    pub fn reset(&mut self) {
        self.discard_pending();
        self.unlock_at = f64::NEG_INFINITY;
    }
    fn show(&mut self, quote: T, now: f64, display: &mut impl FnMut(T) -> bool) {
        self.discard_pending();
        if display(quote) {
            self.unlock_at = now + MIN_DISPLAY_MS;
        }
    }
    /// Offer a quote. The display callback returns false to leave the lock unchanged.
    pub fn offer(
        &mut self,
        quote: T,
        interactive: bool,
        now: f64,
        display: &mut impl FnMut(T) -> bool,
    ) {
        let remaining = self.unlock_at - now;
        if interactive || remaining <= 0.0 {
            self.show(quote, now, display);
        } else {
            self.pending = Some(quote);
            if self.deadline.is_none() {
                self.deadline = Some(now + remaining);
            }
        }
    }
    /// Run the pending timer callback, rescheduling if invoked early.
    pub fn flush(&mut self, now: f64, display: &mut impl FnMut(T) -> bool) {
        let remaining = self.unlock_at - now;
        if remaining > 0.0 {
            self.deadline = Some(now + remaining);
        } else if let Some(quote) = self.pending.take() {
            self.show(quote, now, display);
        } else {
            self.deadline = None;
        }
    }
}
