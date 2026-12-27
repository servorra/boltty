//! The newest part of a command's output, in memory that never outgrows it.

use std::{collections::VecDeque, ops::Deref};

/// How much of a command's output is kept, raw and masked each: the newest 8 MiB.
pub(super) const KEPT_MOST: usize = 8 * 1024 * 1024;

/// The newest [`KEPT_MOST`] bytes of an output. It reads as the deque it holds; only [`KeptOutput::add`] writes to it.
#[derive(Default)]
pub(super) struct KeptOutput(VecDeque<u8>);

impl KeptOutput {
    /// What a server update carried over: at most [`KEPT_MOST`] bytes.
    pub(super) fn carried(bytes: VecDeque<u8>) -> Self {
        Self(bytes)
    }

    /// Adds `bytes` at the end and lets go of the oldest beyond [`KEPT_MOST`]. Room is made before anything is added:
    /// a deque that grows past the limit first doubles its memory, and its contents then wander through all of it.
    pub(super) fn add(&mut self, bytes: &[u8]) {
        let bytes = &bytes[bytes.len().saturating_sub(KEPT_MOST)..];
        let excess = (self.0.len() + bytes.len()).saturating_sub(KEPT_MOST);
        self.0.drain(..excess);
        let needed = self.0.len() + bytes.len();
        if needed > self.0.capacity() {
            // Doubling keeps the copying small while the output grows, up to the limit and no further.
            let room = needed.max(self.0.capacity() * 2).min(KEPT_MOST);
            self.0.reserve_exact(room - self.0.len());
        }
        self.0.extend(bytes);
    }
}

impl Deref for KeptOutput {
    type Target = VecDeque<u8>;

    fn deref(&self) -> &VecDeque<u8> {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The most memory one kept output may take: the limit, and a page for an allocator that rounds up.
    const MEMORY_MOST: usize = KEPT_MOST + 4096;

    /// Adds `pieces` pieces of `size` bytes to `kept` and to a plain deque that adds first and cuts afterwards. Both must
    /// hold the same bytes, and `kept` must stay within its memory after every piece.
    fn same_as_cutting_afterwards(mut kept: KeptOutput, size: usize, pieces: usize) {
        let mut plain = kept.0.clone();
        let mut next = 0u32;
        for piece in 0..pieces {
            let bytes: Vec<u8> = std::iter::repeat_with(|| {
                next = next.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (next >> 24) as u8
            })
            .take(size)
            .collect();
            kept.add(&bytes);
            plain.extend(&bytes);
            plain.drain(..plain.len().saturating_sub(8 * 1024 * 1024));
            assert!(kept.capacity() <= MEMORY_MOST, "{} bytes of memory after piece {piece} of {size}", kept.capacity());
            assert_eq!(kept.len(), plain.len(), "after piece {piece} of {size}");
        }
        assert!(*kept == plain, "pieces of {size} read back differently");
    }

    #[test]
    fn output_of_any_piece_size_reads_the_same_in_8_mib() {
        // Up to the limit, over it, and round the whole deque at least once more.
        for size in [997, 4_096, 65_536, 100_003, 3 << 20, KEPT_MOST - 1, KEPT_MOST, KEPT_MOST + 1, 20 << 20] {
            same_as_cutting_afterwards(KeptOutput::default(), size, (20 << 20) / size + 3);
        }
        same_as_cutting_afterwards(KeptOutput::default(), 0, 2);
    }

    #[test]
    fn output_carried_over_an_update_stays_in_8_mib() {
        for carried in [1, 5_000_000, KEPT_MOST - 1, KEPT_MOST] {
            let mut bytes = VecDeque::with_capacity(carried);
            bytes.extend((0..carried).map(|at| (at % 251) as u8));
            same_as_cutting_afterwards(KeptOutput::carried(bytes), 65_537, 200);
        }
    }
}
