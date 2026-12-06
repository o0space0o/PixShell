pub(super) fn mix_seed(mut bits: u64) -> u64 {
    // The SplitMix64 finalizer. Salt and index identify independent stable streams.
    bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    bits ^ (bits >> 31)
}

pub(super) fn unit(seed: u64, salt: u64, index: u64) -> f32 {
    let bits = mix_seed((seed ^ salt).wrapping_add(index.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
    (bits >> 40) as f32 * (1.0 / 16_777_216.0)
}

pub(super) fn signed_unit(seed: u64, salt: u64, index: u64) -> f32 {
    2.0 * unit(seed, salt, index) - 1.0
}
