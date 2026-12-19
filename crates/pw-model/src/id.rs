//! Generation of block IDs (a shortened form of ULID).
//!
//! The form is `<kind>_<10 characters of time><4 characters of serial number and randomness>` (Crockford
//! base32). Example: `p_01JX4ZB2Q7K3MP`. IDs only need to be unique within the document, so if one clashes
//! with an existing ID, the serial number advances and it is made again.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::block::{BlockId, BlockKind};

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Makes IDs.
#[derive(Clone, Debug)]
pub struct IdGen {
    /// Time (milliseconds). With `None`, reads the current time for every ID.
    fixed_ms: Option<u64>,
    counter: u32,
}

impl Default for IdGen {
    fn default() -> Self {
        Self::new()
    }
}

impl IdGen {
    /// Makes them from the current time and randomness.
    pub fn new() -> Self {
        let mut h = RandomState::new().build_hasher();
        h.write_u8(0);
        Self {
            fixed_ms: None,
            counter: (h.finish() & 0xF_FFFF) as u32,
        }
    }

    /// Makes them from fixed values (for tests; gives the same sequence of IDs).
    pub fn fixed(ms: u64) -> Self {
        Self {
            fixed_ms: Some(ms),
            counter: 0,
        }
    }

    /// A new ID. Avoids IDs for which `exists` returns true.
    pub fn next(&mut self, kind: BlockKind, exists: impl Fn(&BlockId) -> bool) -> BlockId {
        loop {
            let ms = self.fixed_ms.unwrap_or_else(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0)
            });
            let c = self.counter;
            self.counter = self.counter.wrapping_add(1) & 0xF_FFFF;
            let mut s = String::with_capacity(17);
            s.push_str(kind.id_prefix());
            s.push('_');
            encode(&mut s, ms & 0xFFFF_FFFF_FFFF, 10);
            encode(&mut s, c as u64, 4);
            let id = BlockId::new(s).expect("生成した ID は常に正しい形");
            if !exists(&id) {
                return id;
            }
        }
    }
}

fn encode(out: &mut String, v: u64, digits: u32) {
    for i in (0..digits).rev() {
        out.push(CROCKFORD[((v >> (i * 5)) & 31) as usize] as char);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_and_shaped() {
        let mut g = IdGen::fixed(1_766_000_000_000);
        let a = g.next(BlockKind::Paragraph, |_| false);
        let b = g.next(BlockKind::Heading(1), |_| false);
        assert_ne!(a, b);
        assert!(a.as_str().starts_with("p_"));
        assert_eq!(a.as_str().len(), 16);
        // Avoids those that already exist
        let mut g2 = IdGen::fixed(1_766_000_000_000);
        let c = g2.next(BlockKind::Paragraph, |id| *id == a);
        assert_ne!(c, a);
    }
}
