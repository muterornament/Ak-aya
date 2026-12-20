//! Cross-platform resource bounds from the original Rattle policy source.
//! Cargo compiles the contract-free bodies with rustc, not Rattle. Formal
//! checking is deliberately separate; see experimental/rattle/README.md.
include!(concat!(env!("OUT_DIR"), "/search_policy.rs"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_result_and_candidate_bounds() {
        for n in (0..=100_000).chain([u64::MAX - 1, u64::MAX]) {
            assert_eq!(result_limit(n), n.clamp(1, 50));
            assert_eq!(candidate_window(n), n.clamp(1, 50) * 5);
            assert!((5..=250).contains(&candidate_window(n)));
        }
    }

    #[test]
    fn crawl_retry_bound() {
        for n in (0..=100).chain([u64::MAX]) {
            assert_eq!(crawl_retry_seconds(n), 60u64 << n.min(10));
        }
    }
    #[test]
    fn policy_frontier_bounds_without_overflow() {
        for n in (0..=100_000).chain([u64::MAX - 1, u64::MAX]) {
            let expected = (u128::from(n) * 4).min(20_000) as u64;
            assert_eq!(frontier_capacity(n), expected);
        }
    }
}
