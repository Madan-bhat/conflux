//! BitTorrent pieces expressed as the same chunk ranges HTTP downloads use.
//!
//! Each piece is a byte range `[start, end)`. A finished piece has `pos == end`.
//! A piece that is still being fetched has `pos` between `start` and `end`, so
//! the existing chunk map can show it as active. Adjacent finished or waiting
//! pieces are merged so a large torrent does not publish tens of thousands of
//! ranges.

/// `(start, pos, end)` ranges covering `[0, total)`.
pub fn segments_from_pieces(
    total: u64,
    piece_length: u64,
    have: &[bool],
    inflight: &[u32],
) -> Vec<(u64, u64, u64)> {
    if total == 0 || piece_length == 0 {
        return Vec::new();
    }
    let pieces = total.div_ceil(piece_length) as usize;
    let mut segments = Vec::new();
    let mut index = 0usize;
    while index < pieces {
        let state = piece_state(index, have, inflight);
        if state == PieceState::Active {
            let (start, end) = piece_bounds(index, total, piece_length);
            // Mid-piece position marks the chunk active. librqbit's public
            // have bitfield does not include bytes written inside an unfinished piece.
            let pos = if end > start + 1 {
                start + (end - start) / 2
            } else {
                start
            };
            segments.push((start, pos, end));
            index += 1;
            continue;
        }
        let run_start = index;
        index += 1;
        while index < pieces && piece_state(index, have, inflight) == state {
            index += 1;
        }
        let start = run_start as u64 * piece_length;
        let end = (index as u64 * piece_length).min(total);
        let pos = if state == PieceState::Done { end } else { start };
        segments.push((start, pos, end));
    }
    segments
}

pub fn piece_counts(have: &[bool], inflight: &[u32], pieces: u32) -> (u32, u32) {
    let mut done = 0u32;
    let mut active = 0u32;
    for index in 0..pieces as usize {
        match piece_state(index, have, inflight) {
            PieceState::Done => done += 1,
            PieceState::Active => active += 1,
            PieceState::Pending => {}
        }
    }
    (done, active)
}

/// BitTorrent bitfields store piece 0 in the high bit of the first byte.
pub fn have_from_bitfield(bytes: &[u8], pieces: u32) -> Vec<bool> {
    (0..pieces as usize)
        .map(|index| {
            let byte = bytes.get(index / 8).copied().unwrap_or(0);
            byte & (0x80 >> (index % 8)) != 0
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PieceState {
    Done,
    Active,
    Pending,
}

fn piece_state(index: usize, have: &[bool], inflight: &[u32]) -> PieceState {
    if have.get(index).copied().unwrap_or(false) {
        PieceState::Done
    } else if inflight.iter().any(|piece| *piece as usize == index) {
        PieceState::Active
    } else {
        PieceState::Pending
    }
}

fn piece_bounds(index: usize, total: u64, piece_length: u64) -> (u64, u64) {
    let start = index as u64 * piece_length;
    let end = (start + piece_length).min(total);
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::segment::{validate_partition, SegmentState};

    fn partition(segments: &[(u64, u64, u64)], total: u64) -> bool {
        let states: Vec<SegmentState> = segments
            .iter()
            .map(|(start, pos, end)| SegmentState {
                start: *start,
                pos: *pos,
                end: *end,
            })
            .collect();
        validate_partition(&states, total)
    }

    #[test]
    fn merges_finished_and_waiting_runs() {
        let total = 1000;
        let piece = 100;
        let have = vec![true, true, false, false, true, false, false, false, false, false];
        let segments = segments_from_pieces(total, piece, &have, &[]);
        assert!(partition(&segments, total));
        assert_eq!(
            segments,
            vec![(0, 200, 200), (200, 200, 400), (400, 500, 500), (500, 500, 1000)]
        );
        assert_eq!(piece_counts(&have, &[], 10), (3, 0));
    }

    #[test]
    fn keeps_in_flight_pieces_as_separate_active_chunks() {
        let total = 1000;
        let piece = 100;
        let have = vec![true, false, false, true, false, false, false, false, false, false];
        let segments = segments_from_pieces(total, piece, &have, &[1, 2]);
        assert!(partition(&segments, total));
        let active: Vec<_> = segments
            .iter()
            .copied()
            .filter(|(start, pos, end)| *pos > *start && *pos < *end)
            .collect();
        assert_eq!(active.len(), 2);
        assert_eq!(active[0].0, 100);
        assert_eq!(active[1].0, 200);
        assert_eq!(piece_counts(&have, &[1, 2], 10), (2, 2));
    }

    #[test]
    fn reads_bittorrent_bit_order() {
        // Piece 0 and piece 2 are present: 0b1010_0000.
        let have = have_from_bitfield(&[0b1010_0000], 8);
        assert_eq!(have, vec![true, false, true, false, false, false, false, false]);
    }

    #[test]
    fn short_last_piece_covers_the_file() {
        let total = 250;
        let piece = 100;
        let have = vec![true, false, true];
        let segments = segments_from_pieces(total, piece, &have, &[]);
        assert!(partition(&segments, total));
        assert_eq!(segments.last().copied(), Some((200, 250, 250)));
    }
}
