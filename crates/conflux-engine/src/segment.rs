use serde::{Deserialize, Serialize};

pub const SPLIT_ALIGN: u64 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentState {
    pub start: u64,
    pub pos: u64,
    pub end: u64,
}

#[derive(Debug, Clone)]
struct Seg {
    start: u64,
    pos: u64,
    written: u64,
    end: u64,
    owner: Option<u32>,
}

impl Seg {
    fn remaining(&self) -> u64 {
        self.end.saturating_sub(self.pos)
    }
    fn done(&self) -> bool {
        self.pos >= self.end
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Assignment {
    pub seg: usize,
    pub cursor: u64,
}

#[derive(Debug)]
pub struct SegmentTable {
    segs: Vec<Seg>,
    total: Option<u64>,
    min_split: u64,
    splittable: bool,
}

impl SegmentTable {
    pub fn new(total: Option<u64>, min_split: u64, splittable: bool) -> Self {
        let end = total.unwrap_or(u64::MAX);
        Self {
            segs: vec![Seg {
                start: 0,
                pos: 0,
                written: 0,
                end,
                owner: None,
            }],
            total,
            min_split: min_split.max(SPLIT_ALIGN),
            splittable: splittable && total.is_some(),
        }
    }

    pub fn from_states(states: &[SegmentState], total: u64, min_split: u64) -> Self {
        let mut segs: Vec<Seg> = states
            .iter()
            .map(|s| Seg {
                start: s.start,
                pos: s.pos,
                written: s.pos,
                end: s.end,
                owner: None,
            })
            .collect();
        segs.sort_by_key(|s| s.start);
        Self {
            segs,
            total: Some(total),
            min_split: min_split.max(SPLIT_ALIGN),
            splittable: true,
        }
    }

    pub fn total(&self) -> Option<u64> {
        self.total
    }

    pub fn downloaded(&self) -> u64 {
        self.segs.iter().map(|s| s.pos.saturating_sub(s.start)).sum()
    }

    pub fn all_done(&self) -> bool {
        self.segs.iter().all(Seg::done)
    }

    pub fn remaining(&self) -> Option<u64> {
        self.total.map(|_| self.segs.iter().map(Seg::remaining).sum())
    }

    pub fn end_of(&self, seg: usize) -> u64 {
        self.segs[seg].end
    }

    pub fn acquire(&mut self, worker: u32) -> Option<Assignment> {
        if let Some((i, _)) = self
            .segs
            .iter()
            .enumerate()
            .filter(|(_, s)| s.owner.is_none() && !s.done())
            .max_by_key(|(_, s)| s.remaining())
        {
            self.segs[i].owner = Some(worker);
            return Some(Assignment {
                seg: i,
                cursor: self.segs[i].pos,
            });
        }
        if !self.splittable {
            return None;
        }
        let min_split = self.min_split;
        let candidate = self
            .segs
            .iter()
            .enumerate()
            .filter(|(_, s)| s.owner.is_some() && s.remaining() >= 2 * min_split)
            .max_by_key(|(_, s)| s.remaining())
            .map(|(i, _)| i)?;
        let pos = self.segs[candidate].pos;
        let end = self.segs[candidate].end;
        let mid = align_down(pos + (end - pos) / 2);
        if mid <= pos || mid >= end || end - mid < min_split {
            return None;
        }
        self.segs[candidate].end = mid;
        self.segs.push(Seg {
            start: mid,
            pos: mid,
            written: mid,
            end,
            owner: Some(worker),
        });
        Some(Assignment {
            seg: self.segs.len() - 1,
            cursor: mid,
        })
    }

    /// Account `n` bytes at `cursor`. Returns (accepted, stop).
    pub fn advance(&mut self, seg: usize, worker: u32, cursor: u64, n: u64) -> (u64, bool) {
        let s = &mut self.segs[seg];
        if s.owner != Some(worker) || s.done() || cursor >= s.end {
            return (0, true);
        }
        let accept = n.min(s.end - cursor);
        let new = cursor + accept;
        if new > s.pos {
            s.pos = new;
        }
        let stop = s.pos >= s.end;
        if stop {
            s.owner = None;
        }
        (accept, stop)
    }

    pub fn release(&mut self, seg: usize, worker: u32) {
        if let Some(s) = self.segs.get_mut(seg) {
            if s.owner == Some(worker) {
                s.owner = None;
            }
        }
    }

    pub fn on_written(&mut self, seg: usize, offset: u64, len: u64) {
        let s = &mut self.segs[seg];
        let end = offset + len;
        if offset <= s.written {
            s.written = s.written.max(end).min(s.end);
        }
    }

    pub fn complete_unknown(&mut self, seg: usize) {
        let s = &mut self.segs[seg];
        s.end = s.pos;
        s.written = s.pos;
        s.owner = None;
        self.total = Some(s.pos);
    }

    pub fn durable_states(&self) -> Vec<SegmentState> {
        let mut v: Vec<SegmentState> = self
            .segs
            .iter()
            .map(|s| SegmentState {
                start: s.start,
                pos: s.written.min(s.end).max(s.start),
                end: s.end,
            })
            .collect();
        v.sort_by_key(|s| s.start);
        v
    }

    pub fn live_states(&self) -> Vec<SegmentState> {
        let mut v: Vec<SegmentState> = self
            .segs
            .iter()
            .map(|s| SegmentState {
                start: s.start,
                pos: s.pos,
                end: s.end,
            })
            .collect();
        v.sort_by_key(|s| s.start);
        v
    }

    pub fn mark_written_from_pos(&mut self) {
        for s in &mut self.segs {
            s.written = s.pos;
        }
    }

    pub fn views(&self) -> Vec<(u64, u64, u64, Option<u32>)> {
        let mut v: Vec<_> = self
            .segs
            .iter()
            .map(|s| (s.start, s.pos, s.end, s.owner))
            .collect();
        v.sort_by_key(|s| s.0);
        v
    }
}

fn align_down(v: u64) -> u64 {
    v / SPLIT_ALIGN * SPLIT_ALIGN
}

pub fn validate_partition(states: &[SegmentState], total: u64) -> bool {
    if states.is_empty() {
        return false;
    }
    let mut sorted = states.to_vec();
    sorted.sort_by_key(|s| s.start);
    let mut expect = 0;
    for s in &sorted {
        if s.start != expect || s.pos < s.start || s.pos > s.end || s.end < s.start {
            return false;
        }
        expect = s.end;
    }
    expect == total
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    #[test]
    fn splits_largest_remainder() {
        let total = 16 * MIB;
        let mut t = SegmentTable::new(Some(total), MIB, true);
        let a = t.acquire(0).unwrap();
        assert_eq!(a.cursor, 0);
        let b = t.acquire(1).unwrap();
        assert_eq!(b.cursor, 8 * MIB);
        assert!(validate_partition(&t.durable_states(), total));
        t.advance(a.seg, 0, 0, 8 * MIB);
        t.advance(b.seg, 1, 8 * MIB, 8 * MIB);
        assert!(t.all_done());
        assert_eq!(t.downloaded(), total);
    }

    #[test]
    fn rejects_overlap_on_resume() {
        let bad = vec![
            SegmentState {
                start: 0,
                pos: 10,
                end: 50,
            },
            SegmentState {
                start: 40,
                pos: 40,
                end: 100,
            },
        ];
        assert!(!validate_partition(&bad, 100));
    }
}
