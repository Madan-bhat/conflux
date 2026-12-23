use std::sync::Mutex;
use std::time::{Duration, Instant};

use tokio::time::sleep;

/// Token bucket. `rate == 0` means unlimited.
#[derive(Debug)]
pub struct RateLimiter {
    inner: Mutex<Inner>,
}

#[derive(Debug)]
struct Inner {
    rate: u64,
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    pub fn new(rate: u64) -> Self {
        Self {
            inner: Mutex::new(Inner {
                rate,
                tokens: rate as f64,
                last: Instant::now(),
            }),
        }
    }

    pub fn set_rate(&self, rate: u64) {
        let mut g = self.inner.lock().expect("limiter");
        g.rate = rate;
        g.tokens = g.tokens.min(rate as f64);
    }

    pub async fn acquire(&self, bytes: u64) {
        loop {
            let wait = {
                let mut g = self.inner.lock().expect("limiter");
                if g.rate == 0 {
                    return;
                }
                let now = Instant::now();
                let elapsed = now.duration_since(g.last).as_secs_f64();
                g.last = now;
                g.tokens = (g.tokens + elapsed * g.rate as f64).min(g.rate as f64);
                if g.tokens >= bytes as f64 {
                    g.tokens -= bytes as f64;
                    return;
                }
                let need = bytes as f64 - g.tokens;
                g.tokens = 0.0;
                Duration::from_secs_f64(need / g.rate as f64)
            };
            sleep(wait.max(Duration::from_millis(1))).await;
        }
    }
}
