//! Sampling by trace and the ids Wiretap makes up for formats that don't send them.

/// Whether a trace is kept when only `rate` of them are (`WIRETAP_SAMPLE`).
///
/// The answer depends only on the trace id, so every payload of one trace gets the same answer
/// and a trace is never cut in two.
pub fn keeps(trace_id: &str, rate: f64) -> bool {
    if rate >= 1.0 {
        return true;
    }
    if rate <= 0.0 || rate.is_nan() {
        return false;
    }

    #[expect(clippy::cast_precision_loss, reason = "a share, not a count")]
    let share = hash(trace_id.as_bytes()) as f64 / u64::MAX as f64;
    share < rate
}

/// A 16-hex-digit span id made from `seed`, the same every time for the same seed.
pub fn derived_id(seed: &str, part: &str) -> String {
    let mut bytes = Vec::with_capacity(seed.len() + part.len() + 1);
    bytes.extend_from_slice(seed.as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(part.as_bytes());
    format!("{:016x}", hash(&bytes))
}

/// FNV-1a, 64 bits, followed by a mix so close inputs spread over the whole range.
fn hash(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xff51_afd7_ed55_8ccd);
    hash ^ (hash >> 33)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_or_nothing_at_the_ends() {
        assert!(keeps("abc", 1.0));
        assert!(!keeps("abc", 0.0));
    }

    #[test]
    fn about_the_share_asked_for_is_kept() {
        let kept = (0..10_000).filter(|i| keeps(&format!("{i:032x}"), 0.2)).count();
        assert!((1_700..2_300).contains(&kept), "kept {kept}");
    }

    #[test]
    fn the_same_trace_gets_the_same_answer() {
        let first = keeps("4bf92f3577b34da6a3ce929d0e0e4736", 0.5);
        assert!((0..10).all(|_| keeps("4bf92f3577b34da6a3ce929d0e0e4736", 0.5) == first));
    }

    #[test]
    fn derived_ids_are_stable_and_distinct() {
        assert_eq!(derived_id("r_1", "3"), derived_id("r_1", "3"));
        assert_ne!(derived_id("r_1", "3"), derived_id("r_1", "4"));
        assert_eq!(derived_id("r_1", "3").len(), 16);
    }
}
