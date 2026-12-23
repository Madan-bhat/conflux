use crate::ewma::Ewma;

#[derive(Debug, Clone)]
pub struct IfaceStats {
    pub id: String,
    pub bps: Ewma,
    pub rtt_ms: Ewma,
    pub fail: f64,
    pub bytes: u64,
    pub alive: bool,
}

impl IfaceStats {
    pub fn new(id: String) -> Self {
        Self {
            id,
            bps: Ewma::new(0.25),
            rtt_ms: Ewma::new(0.25),
            fail: 0.0,
            bytes: 0,
            alive: true,
        }
    }

    pub fn weight(&self) -> f64 {
        let floor = 64.0 * 1024.0;
        let bps = self.bps.get().max(floor);
        let rtt = if self.rtt_ms.is_ready() {
            self.rtt_ms.get()
        } else {
            50.0
        };
        bps / (1.0 + rtt / 200.0) / (1.0 + self.fail)
    }
}

pub fn connection_shares(stats: &[IfaceStats], budget: usize) -> Vec<(String, usize)> {
    let alive: Vec<&IfaceStats> = stats.iter().filter(|s| s.alive).collect();
    if alive.is_empty() || budget == 0 {
        return Vec::new();
    }
    let mut shares: Vec<(String, usize)> = alive.iter().map(|s| (s.id.clone(), 1)).collect();
    let remaining = budget.saturating_sub(shares.len());
    let total_w: f64 = alive.iter().map(|s| s.weight()).sum::<f64>().max(1.0);
    if remaining == 0 {
        return shares;
    }
    let mut assigned = 0usize;
    for (i, s) in alive.iter().enumerate() {
        let extra = if i + 1 == alive.len() {
            remaining - assigned
        } else {
            ((s.weight() / total_w) * remaining as f64).round() as usize
        };
        shares[i].1 += extra;
        assigned += extra;
    }
    shares
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faster_interface_gets_more_slots() {
        let mut a = IfaceStats::new("fast".into());
        a.bps.update(20_000_000.0);
        a.rtt_ms.update(20.0);
        let mut b = IfaceStats::new("slow".into());
        b.bps.update(2_000_000.0);
        b.rtt_ms.update(40.0);
        let shares = connection_shares(&[a, b], 10);
        let fast = shares.iter().find(|s| s.0 == "fast").unwrap().1;
        let slow = shares.iter().find(|s| s.0 == "slow").unwrap().1;
        assert!(fast > slow);
        assert_eq!(fast + slow, 10);
    }
}
