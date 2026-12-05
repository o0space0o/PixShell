const PAYLOAD_BITS: u32 = 29;
const PAYLOAD_MASK: u32 = (1 << PAYLOAD_BITS) - 1;
const REGION_CANDIDATES: u32 = 512;
const SURVEY_START: u32 = 1 << 27;
const EXPANSION_START: u32 = 1 << 28;
const MIX_FIRST: u32 = 0x9e37_79b1;
const MIX_SECOND: u32 = 0x85eb_ca77;

/// Assign a stable identity to a candidate in a finite 64³ region catalog.
///
/// The candidate ordinal is counted before visibility or boundary cuts.
pub(crate) fn region_identity(cell_ordinal: u32, candidate_ordinal: u32) -> u32 {
    assert!(cell_ordinal < SURVEY_START / REGION_CANDIDATES);
    assert!(candidate_ordinal < REGION_CANDIDATES);
    cell_ordinal * REGION_CANDIDATES + candidate_ordinal
}

/// Assign an identity to an object in the survey separate from the regions.
pub(crate) fn survey_identity(object_ordinal: u32) -> u32 {
    assert!(object_ordinal < SURVEY_START);
    SURVEY_START + object_ordinal
}

/// Candidate identity within an expanded region's separately keyed material catalog.
pub(crate) fn expanded_identity(candidate_ordinal: u32) -> u32 {
    assert!(candidate_ordinal < REGION_CANDIDATES);
    EXPANSION_START + candidate_ordinal
}

/// Pack one formation for both the native renderer and the surface export.
///
/// Use the catalog's material seed. The packed fields are:
///
/// - 0–2: family (elliptical, spiral, irregular, or edge-on)
/// - 3–10: azimuthal phase
/// - 11–15: spiral pitch
/// - 16: handedness
/// - 17–21: dust opacity or asymmetry amplitude
/// - 22–27: nuclear concentration
/// - 28–29: family subtype
/// - 30–31: secondary variation, such as aspect or palette
pub(crate) fn surface_code(seed: u64, identity: u32, family: u32) -> u32 {
    assert!(identity <= PAYLOAD_MASK);
    assert!((1..=4).contains(&family));

    let low = seed as u32;
    let high = (seed >> 32) as u32;
    let mut payload = (identity ^ low ^ high.rotate_left(9)) & PAYLOAD_MASK;
    // Key XOR, right xor-shifts and odd multiplication are all reversible in
    // 29 bits. Distinct identity payloads therefore stay distinct for the
    // a keyed catalog even when surface families or regional ordering differ.
    payload = (payload ^ (payload >> 14)).wrapping_mul(MIX_FIRST) & PAYLOAD_MASK;
    payload = (payload ^ (payload >> 11) ^ high ^ low.rotate_left(7)).wrapping_mul(MIX_SECOND)
        & PAYLOAD_MASK;
    payload ^= payload >> 15;
    (payload << 3) | family
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_namespaces_have_distinct_boundary_slots() {
        assert_eq!(region_identity(0, 0), 0);
        assert_eq!(region_identity(0, 511) + 1, region_identity(1, 0));
        assert_eq!(
            region_identity(64_u32.pow(3) - 1, 511) + 1,
            survey_identity(0)
        );
        assert_eq!(survey_identity(SURVEY_START - 1) + 1, expanded_identity(0));
        assert_eq!(expanded_identity(511), EXPANSION_START + 511);
    }

    #[test]
    fn each_packed_payload_recovers_its_identity_across_all_29_bits() {
        for seed in [0, 1, u64::MAX, 0x5cae_91d9_63af_2e74] {
            let samples = [0, PAYLOAD_MASK]
                .into_iter()
                .chain(
                    (0..PAYLOAD_BITS)
                        .flat_map(|exponent| [1 << exponent, PAYLOAD_MASK ^ (1 << exponent)]),
                )
                .chain(
                    (0..30_000).map(|identity: u32| identity.wrapping_mul(123_457) & PAYLOAD_MASK),
                );
            for identity in samples {
                let surface = surface_code(seed, identity, 3);
                assert_eq!(surface & 7, 3);
                assert_eq!(recover_identity(seed, surface >> 3), identity);
            }
        }
    }

    #[test]
    fn regional_and_survey_formations_cover_all_subtypes_without_reusing_codes() {
        let seed = 0xde74_326a_1fa9_4e53;
        let mut payloads = HashSet::new();
        let mut subtypes = [0; 4];
        let regional = (0..256).flat_map(|cell| {
            (0..326).map(move |candidate| region_identity(cell * 1021, candidate))
        });
        let survey = (0..50_000).map(survey_identity);
        for identity in regional.chain(survey) {
            let surface = surface_code(seed, identity, 1 + identity % 4);
            assert!(payloads.insert(surface >> 3));
            subtypes[((surface >> 28) & 3) as usize] += 1;
        }
        assert_eq!(payloads.len(), 133_456);
        assert!(
            subtypes
                .into_iter()
                .all(|count| (32_000..35_000).contains(&count))
        );
    }

    #[test]
    fn the_same_catalog_candidate_varies_with_every_seed_bit() {
        let identities = [region_identity(21, 100), survey_identity(347)];
        let original = identities.map(|identity| surface_code(0, identity, 2));
        for bit in 0..64 {
            let other = identities.map(|identity| surface_code(1 << bit, identity, 2));
            assert_ne!(other, original);
        }
    }

    fn recover_identity(seed: u64, payload: u32) -> u32 {
        let low = seed as u32;
        let high = (seed >> 32) as u32;
        let payload = undo_xor_shift(payload, 15).wrapping_mul(odd_inverse(MIX_SECOND));
        let payload = undo_xor_shift((payload ^ high ^ low.rotate_left(7)) & PAYLOAD_MASK, 11)
            .wrapping_mul(odd_inverse(MIX_FIRST));
        (undo_xor_shift(payload & PAYLOAD_MASK, 14) ^ low ^ high.rotate_left(9)) & PAYLOAD_MASK
    }

    fn undo_xor_shift(value: u32, shift: u32) -> u32 {
        (shift..PAYLOAD_BITS)
            .step_by(shift as usize)
            .fold(value, |restored, offset| restored ^ (value >> offset))
    }

    fn odd_inverse(value: u32) -> u32 {
        (0..5).fold(1_u32, |inverse, _| {
            inverse.wrapping_mul(2_u32.wrapping_sub(value.wrapping_mul(inverse)))
        })
    }
}
