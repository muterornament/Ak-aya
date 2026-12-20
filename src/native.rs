//! Owned Rust slices at a narrow, allocation-free native C/C++ boundary.
unsafe extern "C" {
    fn ak_rank_accumulate(
        pairs: *const u32,
        count: usize,
        ranks: *const f64,
        degree: *const u32,
        next: *mut f64,
        nodes: usize,
    ) -> std::ffi::c_int;
    fn ak_simhash(hashes: *mut u64, count: usize, result: *mut u64) -> std::ffi::c_int;
}

pub(crate) fn rank_accumulate(
    pairs: &[[u32; 2]],
    ranks: &[f64],
    degree: &[u32],
    next: &mut [f64],
) -> anyhow::Result<()> {
    anyhow::ensure!(ranks.len() == degree.len() && ranks.len() == next.len());
    anyhow::ensure!(pairs.len() <= 1024);
    // SAFETY: each pair is two contiguous u32s; all arrays are alive, length-checked,
    // and next is exclusively borrowed. C checks every index and retains no pointers.
    let ok = unsafe {
        ak_rank_accumulate(
            pairs.as_ptr().cast(),
            pairs.len(),
            ranks.as_ptr(),
            degree.as_ptr(),
            next.as_mut_ptr(),
            ranks.len(),
        )
    };
    anyhow::ensure!(ok == 1, "invalid link graph");
    Ok(())
}

pub(crate) fn simhash(hashes: &mut [u64]) -> Option<u64> {
    if !(24..=4094).contains(&hashes.len()) {
        return None;
    }
    let mut output = 0;
    // SAFETY: native sorts the exclusive, length-bounded slice in place, writes
    // one u64 result and retains no pointers.
    let ok = unsafe { ak_simhash(hashes.as_mut_ptr(), hashes.len(), &mut output) };
    (ok == 1).then_some(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rank_bounds_and_simhash_votes() {
        let mut next = [0.0; 2];
        rank_accumulate(&[[0, 1]], &[0.5, 0.5], &[1, 0], &mut next).unwrap();
        assert!((next[1] - 0.425).abs() < 1e-12);
        assert!(rank_accumulate(&[[2, 1]], &[0.5, 0.5], &[1, 0], &mut next).is_err());
        assert!(rank_accumulate(&[[1, 0]], &[0.5, 0.5], &[1, 0], &mut next).is_err());
        assert!(simhash(&mut [1; 64]).is_none());
        let mut samples: Vec<u64> = (0..32).map(|i| i | (1 << 63)).collect();
        assert_eq!(simhash(&mut samples), Some(1 << 63));
    }
}
