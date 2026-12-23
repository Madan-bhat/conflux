use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Bytes arrive in bursts as socket buffers flush, so a rate taken between two
/// nearby samples jumps around. Averaging over a few seconds keeps the reading
/// honest without flickering.
const WINDOW: Duration = Duration::from_secs(3);
/// A sample that lands only a few milliseconds after the last one must not turn
/// one burst into a speed the connection never held.
const MIN_SPAN: Duration = Duration::from_secs(1);

/// Counts bytes as they arrive and reports a rate only when asked, on the
/// caller's clock. Bursts that fall between two readings do not change the rate.
#[derive(Debug, Default)]
pub struct SpeedMeter {
    total: u64,
    readings: VecDeque<(u64, Instant)>,
}

impl SpeedMeter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record the bytes received so far. The rate is read separately.
    pub fn observe(&mut self, total: u64) {
        self.total = total;
    }

    /// Bytes per second over the last few seconds, as of `now`.
    pub fn read(&mut self, now: Instant) -> f64 {
        self.readings.push_back((self.total, now));
        while self.readings.len() > 2 {
            let second = self.readings[1].1;
            if now.saturating_duration_since(second) >= WINDOW {
                self.readings.pop_front();
            } else {
                break;
            }
        }
        let (oldest_bytes, oldest_time) = self.readings.front().copied().unwrap_or((self.total, now));
        let span = now
            .saturating_duration_since(oldest_time)
            .max(MIN_SPAN)
            .as_secs_f64();
        self.total.saturating_sub(oldest_bytes) as f64 / span
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_burst_is_spread_over_at_least_a_second() {
        let start = Instant::now();
        let mut meter = SpeedMeter::new();
        meter.observe(0);
        assert_eq!(meter.read(start), 0.0);
        meter.observe(7_000_000);
        let rate = meter.read(start + Duration::from_millis(10));
        assert!((rate - 7_000_000.0).abs() < 1.0, "rate was {rate}");
    }

    #[test]
    fn the_rate_follows_bytes_across_the_window() {
        let start = Instant::now();
        let mut meter = SpeedMeter::new();
        meter.observe(0);
        meter.read(start);
        meter.observe(3_000_000);
        let rate = meter.read(start + Duration::from_secs(3));
        assert!((rate - 1_000_000.0).abs() < 1.0, "rate was {rate}");
    }

    #[test]
    fn a_pause_in_arrivals_pulls_the_rate_down() {
        let start = Instant::now();
        let mut meter = SpeedMeter::new();
        meter.observe(0);
        meter.read(start);
        meter.observe(4_000_000);
        meter.read(start + Duration::from_secs(1));
        let rate = meter.read(start + Duration::from_secs(3));
        assert!((rate - 4_000_000.0 / 3.0).abs() < 1.0, "rate was {rate}");
    }
}
